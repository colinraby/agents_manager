// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Agent Control, the app: a menu bar item, a popout of staff cards, and
//! the office window, all drawn from one engine running in the background.

mod dots;

use dots::Dot;
use gc_core::describe::find_tickets;
use gc_core::{Agent, Office, State, Ticket};
use gc_runtime::jira::{branch_of, Jira};
use gc_runtime::recurring::{self, Schedule, Task};
use gc_runtime::{
    append_app_event, home_dir, load_settings, now, open_session, reconcile, roll_call, snapshot, wording, Live, LogTail,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

const POPOUT: &str = "popout";
const OFFICE: &str = "office";
const TRAY: &str = "main";
const POPOUT_WIDTH: f64 = 380.0;
const TICK: Duration = Duration::from_millis(400);
const ROLL_CALL_EVERY: f64 = 10.0;
/// How many small-model calls may run at once.
const WORDING_AT_ONCE: usize = 2;

#[derive(Default)]
struct Shared {
    snapshot: Value,
    agents: HashMap<String, Agent>,
    tickets: BTreeMap<String, Ticket>,
    projects: Option<Vec<String>>,
    /// Folders that have a live Claude Code session, so VS Code very likely
    /// has them open already.
    live_folders: HashSet<String>,
    popout_hidden_at: Option<Instant>,
}

type SharedState = Arc<Mutex<Shared>>;

fn record(action: Value) -> Result<(), String> {
    append_app_event(&home_dir(), action).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_snapshot(state: tauri::State<SharedState>) -> Value {
    state.lock().unwrap().snapshot.clone()
}

#[tauri::command]
fn close_out(session_id: String) -> Result<(), String> {
    record(json!({ "kind": "close_out", "session_id": session_id }))
}

#[tauri::command]
fn rename_agent(session_id: String, title: String) -> Result<(), String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("A title cannot be empty.".to_string());
    }
    record(json!({ "kind": "rename", "session_id": session_id, "title": title }))
}

/// The person's own name for a project, shown wherever its agents are.
#[tauri::command]
fn rename_project(root: String, name: String) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || root.is_empty() {
        return Err("A project needs a name.".to_string());
    }
    record(json!({ "kind": "name_repo", "root": root, "name": name }))
}

/// The colour the person picked for a project. It stays with that project.
#[tauri::command]
fn color_project(root: String, color: u32) -> Result<(), String> {
    if root.is_empty() || color >= gc_runtime::repos::COLORS {
        return Err("That is not one of the project colours.".to_string());
    }
    record(json!({ "kind": "color_repo", "root": root, "color": color }))
}

#[tauri::command]
fn link_ticket(session_id: String, key: String) -> Result<(), String> {
    let key = key.trim().to_uppercase();
    if key.is_empty() {
        return Err("Type a ticket key, such as APP-231.".to_string());
    }
    record(json!({ "kind": "link_ticket", "session_id": session_id, "key": key }))
}

#[tauri::command]
fn unlink_ticket(session_id: String, key: String) -> Result<(), String> {
    record(json!({ "kind": "unlink_ticket", "session_id": session_id, "key": key }))
}

/// The person has looked at a finished agent's result, or wants it back in
/// their review pile.
#[tauri::command]
fn mark_reviewed(session_id: String, reviewed: bool) -> Result<(), String> {
    record(json!({ "kind": if reviewed { "reviewed" } else { "unreviewed" }, "session_id": session_id }))
}

#[tauri::command]
fn looked(session_id: String) -> Result<(), String> {
    record(json!({ "kind": "looked", "session_id": session_id }))
}

#[tauri::command]
fn open_agent(session_id: String, state: tauri::State<SharedState>) -> Result<(), String> {
    let agent = state
        .lock()
        .unwrap()
        .agents
        .get(&session_id)
        .cloned()
        .ok_or("That agent has left its desk.")?;
    let settings = load_settings(&home_dir());
    open_session(&agent, settings.select_session).map_err(|e| e.to_string())?;
    record(json!({ "kind": "looked", "session_id": session_id }))
}

#[tauri::command]
fn resize_popout(height: f64, app: AppHandle) {
    if let Some(window) = app.get_webview_window(POPOUT) {
        let _ = window.set_size(tauri::LogicalSize::new(POPOUT_WIDTH, height.clamp(120.0, 760.0)));
    }
}

#[tauri::command]
fn hide_popout(app: AppHandle) {
    if let Some(window) = app.get_webview_window(POPOUT) {
        let _ = window.hide();
    }
}

#[tauri::command]
async fn show_office(app: AppHandle, launch: Option<bool>) -> Result<(), String> {
    open_office(&app, launch.unwrap_or(false))
}

#[derive(serde::Deserialize)]
struct LaunchRequest {
    cwd: String,
    task: String,
    #[serde(default)]
    tickets: String,
    /// Set to put the task on the calendar.
    #[serde(default)]
    repeat: Option<Schedule>,
    #[serde(default)]
    name: String,
    /// False when the task is only being scheduled.
    #[serde(default = "yes")]
    start_now: bool,
}

fn yes() -> bool {
    true
}

fn start_in_vscode(cwd: &str, task: &str, shared: &SharedState) -> Result<(), String> {
    if !std::path::Path::new(cwd).is_dir() {
        return Err(format!("There is no folder at {cwd}."));
    }
    let window_is_open = shared.lock().unwrap().live_folders.contains(cwd);
    gc_runtime::launch_in_vscode(cwd, task, window_is_open).map_err(|e| e.to_string())
}

/// Launch: VS Code opens the project with the task typed in, and the person
/// presses Enter there. With a schedule, the task also goes on the calendar.
#[tauri::command]
async fn launch_agent(request: LaunchRequest, state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let cwd = request.cwd.trim().trim_end_matches('/').to_string();
    let mut task = request.task.trim().to_string();
    if cwd.is_empty() || task.is_empty() {
        return Err("Choose a project and describe the task.".to_string());
    }
    // Ticket keys go into the task itself, so the agent and Agent Control
    // both see them.
    let keys = find_tickets(&request.tickets.to_uppercase());
    if !keys.is_empty() {
        task.push_str(&format!("\n\nJira: {}", keys.join(", ")));
    }
    if let Some(schedule) = request.repeat {
        let home = home_dir();
        let mut tasks = recurring::load(&home);
        let name = match request.name.trim() {
            "" => gc_core::describe::title_from_prompt(&task).unwrap_or_else(|| "Recurring task".to_string()),
            given => given.to_string(),
        };
        tasks.push(Task {
            id: format!("r{}", (now() * 1000.0) as u64),
            name,
            cwd: cwd.clone(),
            prompt: task.clone(),
            schedule,
            created: now(),
            last_run: request.start_now.then(now),
        });
        recurring::save(&home, &tasks).map_err(|e| e.to_string())?;
    }
    if request.start_now {
        start_in_vscode(&cwd, &task, state.inner())?;
    }
    Ok(())
}

/// Runs a recurring task now, the same way Launch does, and turns its
/// calendar card to the next date.
#[tauri::command]
async fn run_recurring(id: String, state: tauri::State<'_, SharedState>) -> Result<(), String> {
    let home = home_dir();
    let mut tasks = recurring::load(&home);
    let task = tasks.iter_mut().find(|t| t.id == id).ok_or("That task is no longer on the calendar.")?;
    start_in_vscode(&task.cwd, &task.prompt, state.inner())?;
    task.last_run = Some(now());
    recurring::save(&home, &tasks).map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_recurring(id: String) -> Result<(), String> {
    let home = home_dir();
    let mut tasks = recurring::load(&home);
    tasks.retain(|t| t.id != id);
    recurring::save(&home, &tasks).map_err(|e| e.to_string())
}

fn open_office(app: &AppHandle, launch: bool) -> Result<(), String> {
    if let Some(popout) = app.get_webview_window(POPOUT) {
        let _ = popout.hide();
    }
    // The full window is a normal window, so the app shows in the Dock
    // while it is open.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    match app.get_webview_window(OFFICE) {
        Some(window) => {
            let _ = window.unminimize();
            if launch {
                let _ = app.emit_to(OFFICE, "launch-sheet", ());
            }
            window.show().and_then(|_| window.set_focus()).map_err(|e| e.to_string())
        }
        None => WebviewWindowBuilder::new(app, OFFICE, WebviewUrl::App((if launch { "office.html#launch" } else { "office.html" }).into()))
            .title("Agent Control")
            .inner_size(1280.0, 840.0)
            .min_inner_size(520.0, 480.0)
            .build()
            .map(|_| ())
            .map_err(|e| e.to_string()),
    }
}

/// Opens the page an automation gave for its review. Only web links are
/// ever kept from a report, so this cannot start a program or open a file.
#[tauri::command]
fn open_automation(id: String) -> Result<(), String> {
    let link = gc_runtime::automations::link(&home_dir(), &id).ok_or("That automation gave no page to open.")?;
    std::process::Command::new("/usr/bin/open").arg(link).status().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_ticket(key: String) -> Result<(), String> {
    let jira = Jira::from_settings(&load_settings(&home_dir())).ok_or("Jira is not set up.")?;
    if !gc_runtime::jira::is_ticket_key(&key) {
        return Err("That is not a ticket key.".to_string());
    }
    std::process::Command::new("/usr/bin/open").arg(jira.browse_url(&key)).status().map(|_| ()).map_err(|e| e.to_string())
}

/// Whether Agent Control starts when the person logs in. Off until they
/// turn it on.
#[tauri::command]
fn opens_at_login(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_opens_at_login(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let launcher = app.autolaunch();
    let result = if enabled { launcher.enable() } else { launcher.disable() };
    result.map_err(|e| e.to_string())?;
    Ok(launcher.is_enabled().unwrap_or(enabled))
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

/// A display, measured in points. macOS places windows in points across all
/// displays, while a display reports itself in its own pixels, so everything
/// here is converted before any arithmetic.
struct Screen {
    x: f64,
    y: f64,
    width: f64,
    scale: f64,
}

fn screens(window: &tauri::WebviewWindow) -> Vec<Screen> {
    window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let scale = m.scale_factor();
            Screen {
                x: m.position().x as f64 / scale,
                y: m.position().y as f64 / scale,
                width: m.size().width as f64 / scale,
                scale,
            }
        })
        .collect()
}

/// Finds the display a pixel position belongs to and returns that position
/// in points. A pixel position only makes sense in its own display's scale,
/// so each display is tried with its own.
fn locate(screens: &[Screen], pixel_x: f64, pixel_y: f64) -> Option<(&Screen, f64, f64)> {
    screens.iter().find_map(|screen| {
        let (x, y) = (pixel_x / screen.scale, pixel_y / screen.scale);
        let inside = x >= screen.x && x < screen.x + screen.width && y >= screen.y - 1.0;
        inside.then_some((screen, x, y))
    })
}

fn show_popout_at(window: &tauri::WebviewWindow, x: f64, y: f64) {
    let _ = window.set_position(tauri::LogicalPosition::new(x, y));
    let _ = window.show();
    let _ = window.set_focus();
}

/// Shows the popout under the menu bar item, or hides it if it is showing.
fn toggle_popout(app: &AppHandle, rect: tauri::Rect) {
    let Some(window) = app.get_webview_window(POPOUT) else { return };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    // Clicking the item while the popout is open first takes focus from it,
    // which hides it. That same click must not open it again.
    let just_hidden = app
        .state::<SharedState>()
        .lock()
        .unwrap()
        .popout_hidden_at
        .is_some_and(|at| at.elapsed() < Duration::from_millis(300));
    if just_hidden {
        return;
    }
    let item = rect.position.to_physical::<f64>(1.0);
    let item_size = rect.size.to_physical::<f64>(1.0);
    let screens = screens(&window);
    match locate(&screens, item.x, item.y) {
        Some((screen, x, y)) => {
            let (width, height) = (item_size.width / screen.scale, item_size.height / screen.scale);
            let left = screen.x + 8.0;
            let right = (screen.x + screen.width - POPOUT_WIDTH - 8.0).max(left);
            show_popout_at(&window, (x + width / 2.0 - POPOUT_WIDTH / 2.0).clamp(left, right), y + height + 4.0);
        }
        None => show_popout_at(&window, item.x, item.y + item_size.height + 4.0),
    }
}

/// The keyboard way in: shows the popout at the top right of the screen the
/// pointer is on. It works even when the menu bar is too full to show the item.
fn toggle_popout_at_corner(app: &AppHandle) {
    let Some(window) = app.get_webview_window(POPOUT) else { return };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    let screens = screens(&window);
    let pointer = app.cursor_position().ok();
    let screen = pointer.and_then(|p| locate(&screens, p.x, p.y)).map(|(screen, _, _)| screen).or(screens.first());
    match screen {
        Some(screen) => show_popout_at(&window, screen.x + screen.width - POPOUT_WIDTH - 12.0, screen.y + 40.0),
        None => {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

fn is_dark(app: &AppHandle) -> bool {
    app.get_webview_window(POPOUT)
        .and_then(|w| w.theme().ok())
        .is_some_and(|theme| theme == tauri::Theme::Dark)
}

fn update_tray(app: &AppHandle, office: &Office, dark: bool) {
    let Some(tray) = app.tray_by_id(TRAY) else { return };
    // One dot per agent, grouped by state so the lit ones sit together:
    // dormant agents on the left, then results to review, then working,
    // then waiting on the right beside the count.
    let mut dots: Vec<Dot> = office
        .desks
        .values()
        .map(|agent| match agent.state {
            State::NotWorking { .. } if agent.needs_review() => Dot::Review,
            State::NotWorking { .. } => Dot::NotWorking,
            State::Working => Dot::Working,
            State::Waiting { .. } => Dot::Waiting,
        })
        .collect();
    dots.sort_by_key(|dot| match dot {
        Dot::Open | Dot::NotWorking => 0,
        Dot::Review => 1,
        Dot::Working => 2,
        Dot::Waiting => 3,
    });
    let (pixels, width, height) = dots::render(&dots, dark);
    let _ = tray.set_icon(Some(Image::new_owned(pixels, width, height)));
    let counts = office.counts();
    let _ = tray.set_tooltip(Some(format!(
        "Agent Control: {} waiting on feedback, {} working, {} to review, {} dormant",
        counts.waiting,
        counts.working,
        counts.to_review,
        counts.not_working - counts.to_review
    )));
}

/// A small file other tools can read to see that the app is alive and what
/// it believes. It holds states and names only, never what agents said.
fn write_status(home: &std::path::Path, office: &Office) {
    let desks: Vec<Value> = office
        .desks
        .values()
        .map(|a| {
            let state = match a.state {
                State::Working => "working",
                State::Waiting { .. } => "waiting",
                State::NotWorking { .. } => "not_working",
            };
            json!({ "desk": a.desk, "name": a.name, "state": state, "to_review": a.needs_review(), "since": a.since, "surface": a.surface })
        })
        .collect();
    let status = json!({ "updated": now(), "pid": std::process::id(), "counts": office.counts(), "desks": desks });
    let _ = std::fs::write(home.join("status.json"), status.to_string());
}

/// The background loop: follow the logs, check the roll call, ask for
/// missing wording, and tell the surfaces when anything changed.
fn engine(app: AppHandle, shared: SharedState) {
    let home = home_dir();
    gc_runtime::prune_captures(&home);
    let mut tail = LogTail::default();
    let mut office = Office::new();
    let mut live: Option<HashMap<String, Live>> = None;

    let (roll_tx, roll_rx) = mpsc::channel::<(f64, Option<HashMap<String, Live>>)>();
    let mut roll_running = false;
    let mut last_roll = 0.0_f64;

    let mut asked: HashSet<String> = HashSet::new();
    let wording_running = Arc::new(AtomicUsize::new(0));
    let mut settings = load_settings(&home);
    let mut settings_read = Instant::now();

    let mut repos = gc_runtime::repos::Recorder::default();
    // What automations last reported. Their files are small, so they are
    // read again every few seconds instead of on every tick.
    let mut automations = gc_runtime::automations::load(&home);
    let mut automations_read = Instant::now();

    let mut published = String::new();
    let mut published_dark = None;

    loop {
        for record in tail.poll(&home) {
            office.apply(&record);
        }

        // Which project each agent works in, looked up once per folder.
        repos.record_new(&home, &office);

        // The roll call starts a process, so it runs on its own thread.
        if !roll_running && now() - last_roll > ROLL_CALL_EVERY {
            roll_running = true;
            let sender = roll_tx.clone();
            std::thread::spawn(move || {
                let taken_at = now();
                let _ = sender.send((taken_at, roll_call()));
            });
        }
        if let Ok((taken_at, result)) = roll_rx.try_recv() {
            roll_running = false;
            last_roll = now();
            if let Some(result) = result {
                reconcile(&mut office, &result, taken_at, now());
                live = Some(result);
            }
        }

        if settings_read.elapsed() > Duration::from_secs(5) {
            settings = load_settings(&home);
            settings_read = Instant::now();
        }
        if settings.wording {
            for job in wording::plan(&office, &asked) {
                if wording_running.load(Ordering::SeqCst) >= WORDING_AT_ONCE {
                    break;
                }
                asked.insert(job.key.clone());
                wording_running.fetch_add(1, Ordering::SeqCst);
                let (home, running) = (home.clone(), wording_running.clone());
                std::thread::spawn(move || {
                    if let Some(action) = wording::run(&job) {
                        let _ = append_app_event(&home, action);
                    }
                    running.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }

        let mut current = snapshot(&office, live.as_ref(), now());
        current["recurring"] = json!(recurring::views(&recurring::load(&home), now()));
        if automations_read.elapsed() >= Duration::from_secs(5) {
            automations = gc_runtime::automations::load(&home);
            automations_read = Instant::now();
        }
        current["automations"] = json!(gc_runtime::automations::views(&automations, now()));
        let mut comparable = current.clone();
        comparable["now"] = Value::Null;
        let text = comparable.to_string();
        let dark = is_dark(&app);
        if text != published || published_dark != Some(dark) {
            published = text;
            published_dark = Some(dark);
            {
                let mut state = shared.lock().unwrap();
                state.snapshot = current.clone();
                state.agents = office.desks.values().map(|a| (a.session_id.clone(), a.clone())).collect();
                state.tickets = office.tickets.clone();
                state.projects = office.projects.clone();
                state.live_folders = live.iter().flat_map(|l| l.values().map(|s| s.cwd.clone())).collect();
            }
            let _ = app.emit("office", &current);
            update_tray(&app, &office, dark);
            write_status(&home, &office);
        }
        std::thread::sleep(TICK);
    }
}

/// Keeps ticket status current, read-only. It links tickets named in an
/// agent's git branch, and records what Jira says about every linked ticket.
/// Everything it learns goes into the log as app records, like any other
/// fact, so the engine stays the only place that decides what a card shows.
fn jira_loop(shared: SharedState) {
    let home = home_dir();
    let mut last_full_check = Instant::now() - Duration::from_secs(3600);
    let mut last_keys: BTreeSet<String> = BTreeSet::new();
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let Some(jira) = Jira::from_settings(&load_settings(&home)) else { continue };
        let (agents, tickets, projects) = {
            let state = shared.lock().unwrap();
            (state.agents.values().cloned().collect::<Vec<_>>(), state.tickets.clone(), state.projects.clone())
        };
        let keys: BTreeSet<String> = agents.iter().flat_map(|a| a.tickets.iter().cloned()).collect();
        // A full check runs once a minute, or at once when a ticket is linked.
        let due = last_full_check.elapsed() > Duration::from_secs(60) || keys != last_keys;
        if !due {
            continue;
        }
        last_full_check = Instant::now();
        last_keys = keys.clone();

        let Some(projects) = projects else {
            if let Some(found) = jira.projects() {
                let _ = append_app_event(&home, json!({ "kind": "projects", "keys": found }));
            }
            last_full_check = Instant::now() - Duration::from_secs(3600); // come straight back once they are known
            continue;
        };
        for agent in &agents {
            let Some(branch) = branch_of(&agent.cwd) else { continue };
            for key in find_tickets(&branch) {
                let real = key.split('-').next().is_some_and(|prefix| projects.iter().any(|p| p == prefix));
                if real && !agent.tickets.contains(&key) && !agent.unlinked.contains(&key) {
                    let _ = append_app_event(
                        &home,
                        json!({ "kind": "link_ticket", "session_id": agent.session_id, "key": key, "auto": true }),
                    );
                }
            }
        }
        for key in &keys {
            if let Some(ticket) = jira.ticket(key) {
                if tickets.get(key) != Some(&ticket) {
                    let _ = append_app_event(
                        &home,
                        json!({ "kind": "ticket", "key": key, "summary": ticket.summary, "status": ticket.status, "category": ticket.category }),
                    );
                }
            }
        }
    }
}

fn main() {
    let shared: SharedState = Arc::new(Mutex::new(Shared::default()));
    let for_engine = shared.clone();

    let app = tauri::Builder::default()
        .manage(shared)
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            close_out,
            rename_agent,
            rename_project,
            mark_reviewed,
            color_project,
            link_ticket,
            unlink_ticket,
            looked,
            open_agent,
            resize_popout,
            hide_popout,
            show_office,
            launch_agent,
            run_recurring,
            remove_recurring,
            open_ticket,
            open_automation,
            opens_at_login,
            set_opens_at_login,
            quit
        ])
        .setup(move |app| {
            // A menu bar app: no Dock icon until the full window opens.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            WebviewWindowBuilder::new(app, POPOUT, WebviewUrl::App("popout.html".into()))
                .title("Agent Control")
                .inner_size(POPOUT_WIDTH, 420.0)
                .decorations(false)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible(false)
                .build()?;

            let (pixels, width, height) = dots::render(&[], false);
            TrayIconBuilder::with_id(TRAY)
                .icon(Image::new_owned(pixels, width, height))
                .tooltip("Agent Control")
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = event {
                        toggle_popout(tray.app_handle(), rect);
                    }
                })
                .build(app)?;

            app.handle().plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))?;

            // Control-Option-G opens the popout from anywhere. If another app
            // already owns that shortcut, the menu bar item still works.
            app.handle().plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_handler(|app, _shortcut, event| {
                        if event.state() == ShortcutState::Pressed {
                            toggle_popout_at_corner(app);
                        }
                    })
                    .build(),
            )?;
            let _ = app.global_shortcut().register(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyG));

            let handle = app.handle().clone();
            let for_jira = for_engine.clone();
            std::thread::spawn(move || engine(handle, for_engine));
            std::thread::spawn(move || jira_loop(for_jira));
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Focused(false) if window.label() == POPOUT => {
                let _ = window.hide();
                if let Some(state) = window.try_state::<SharedState>() {
                    state.lock().unwrap().popout_hidden_at = Some(Instant::now());
                }
            }
            WindowEvent::Destroyed if window.label() == OFFICE => {
                #[cfg(target_os = "macos")]
                let _ = window.app_handle().set_activation_policy(tauri::ActivationPolicy::Accessory);
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("Agent Control could not start");

    // Closing every window must not quit a menu bar app.
    app.run(|app, event| match event {
        tauri::RunEvent::ExitRequested { api, code, .. } => {
            if code.is_none() {
                api.prevent_exit();
            }
        }
        // Opening the app again while it is running shows the full window.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => {
            let _ = open_office(app, false);
        }
        _ => {}
    });
}
