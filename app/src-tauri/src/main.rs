// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Ground Control, the app: a menu bar item, a popout of staff cards, and
//! the office window, all drawn from one engine running in the background.

mod dots;

use dots::Dot;
use gc_core::{Agent, Office, State};
use gc_runtime::{
    append_app_event, home_dir, load_settings, now, open_session, reconcile, roll_call, snapshot, wording, Live, LogTail,
};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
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
async fn show_office(app: AppHandle) -> Result<(), String> {
    open_office(&app)
}

fn open_office(app: &AppHandle) -> Result<(), String> {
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
            window.show().and_then(|_| window.set_focus()).map_err(|e| e.to_string())
        }
        None => WebviewWindowBuilder::new(app, OFFICE, WebviewUrl::App("office.html".into()))
            .title("Ground Control")
            .inner_size(1280.0, 840.0)
            .min_inner_size(520.0, 480.0)
            .build()
            .map(|_| ())
            .map_err(|e| e.to_string()),
    }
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
    let last_desk = office.desks.keys().max().copied().unwrap_or(0);
    let dots: Vec<Dot> = (1..=last_desk)
        .map(|desk| match office.desks.get(&desk).map(|a| &a.state) {
            Some(State::Waiting { .. }) => Dot::Waiting,
            Some(State::Working) => Dot::Working,
            Some(State::NotWorking { .. }) => Dot::NotWorking,
            None => Dot::Open,
        })
        .collect();
    let (pixels, width, height) = dots::render(&dots, dark);
    let _ = tray.set_icon(Some(Image::new_owned(pixels, width, height)));
    let counts = office.counts();
    let _ = tray.set_tooltip(Some(format!(
        "Ground Control: {} waiting on feedback, {} working, {} not working",
        counts.waiting, counts.working, counts.not_working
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
            json!({ "desk": a.desk, "name": a.name, "state": state, "since": a.since, "surface": a.surface })
        })
        .collect();
    let status = json!({ "updated": now(), "pid": std::process::id(), "counts": office.counts(), "desks": desks });
    let _ = std::fs::write(home.join("status.json"), status.to_string());
}

/// The background loop: follow the logs, check the roll call, ask for
/// missing wording, and tell the surfaces when anything changed.
fn engine(app: AppHandle, shared: SharedState) {
    let home = home_dir();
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

    let mut published = String::new();
    let mut published_dark = None;

    loop {
        for record in tail.poll(&home) {
            office.apply(&record);
        }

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

        let current = snapshot(&office, live.as_ref(), now());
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
            }
            let _ = app.emit("office", &current);
            update_tray(&app, &office, dark);
            write_status(&home, &office);
        }
        std::thread::sleep(TICK);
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
            link_ticket,
            unlink_ticket,
            looked,
            open_agent,
            resize_popout,
            hide_popout,
            show_office,
            quit
        ])
        .setup(move |app| {
            // A menu bar app: no Dock icon until the full window opens.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            WebviewWindowBuilder::new(app, POPOUT, WebviewUrl::App("popout.html".into()))
                .title("Ground Control")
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
                .tooltip("Ground Control")
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = event {
                        toggle_popout(tray.app_handle(), rect);
                    }
                })
                .build(app)?;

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
            std::thread::spawn(move || engine(handle, for_engine));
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
        .expect("Ground Control could not start");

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
            let _ = open_office(app);
        }
        _ => {}
    });
}
