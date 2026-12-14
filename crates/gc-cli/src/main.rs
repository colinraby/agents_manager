//! `gc`: Agent Control in the terminal.
//!
//! Proves the engine against live sessions before any window exists, and
//! stays useful afterwards for replaying logs.

use chrono::{Local, TimeZone};
use gc_core::{Agent, Office, Record, State, WaitKind};
use gc_runtime::{append_app_event, home_dir as home, load_records, now, read_lines, reconcile, roll_call, wording, Live};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::Path;
use std::time::Duration;

const USAGE: &str = "gc, Agent Control in the terminal

  gc                      show the office now
  gc watch                keep showing it, refreshed every second
  gc backroom             list open sessions that have no desk
  gc close <desk>         close an agent out
  gc reviewed <desk>      mark a finished agent's result as reviewed (gc unreviewed to undo)
  gc rename <desk> <title>
  gc link <desk> <KEY>    link a Jira ticket (gc unlink to remove)
  gc launch <folder> <task>  open VS Code on a project with a task typed in
  gc jira [KEY ...]       check the Jira connection and look up tickets
  gc json                 print the office as JSON
  gc wording              ask the small model for any missing wording, once
  gc retitle              ask it to name every agent's overall work again
  gc replay <file.jsonl>  show the office a log file produces

Logs are read from ~/.ground-control (set GC_HOME to change).";

fn clock(ts: f64) -> String {
    Local.timestamp_opt(ts as i64, 0).single().map(|t| t.format("%-H:%M").to_string()).unwrap_or_default()
}

fn span(secs: f64) -> String {
    let mins = (secs.max(0.0) / 60.0) as u64;
    match mins {
        0 => "just now".to_string(),
        1..=119 => format!("{mins} min"),
        _ => format!("{} h {:02} min", mins / 60, mins % 60),
    }
}

fn current_office(home: &Path) -> (Office, Option<HashMap<String, Live>>) {
    let mut office = Office::from_records(&load_records(home));
    let taken_at = now();
    let live = roll_call();
    if let Some(live) = &live {
        reconcile(&mut office, live, taken_at, now());
    }
    (office, live)
}

fn fit(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count <= width {
        format!("{text}{}", " ".repeat(width - count))
    } else {
        let cut: String = text.chars().take(width.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

fn tickets(agent: &Agent) -> String {
    if agent.tickets.is_empty() {
        String::new()
    } else {
        format!("  [{}]", agent.tickets.join(" "))
    }
}

/// What automations last reported, for the terminal view.
fn automations(home: &Path, now: f64) -> String {
    let reports = gc_runtime::automations::load(home);
    if reports.is_empty() {
        return String::new();
    }
    let mut out = String::from("\nAUTOMATIONS\n");
    for report in &reports {
        let waiting = match (report.to_review, report.unit.as_deref()) {
            (Some(0), _) => "nothing to review".to_string(),
            (Some(n), Some(unit)) => format!("{n} {unit} to review"),
            (Some(n), None) => format!("{n} to review"),
            (None, _) => String::new(),
        };
        let checked = if gc_runtime::automations::late(report, now) { "has not reported since" } else { "checked" };
        out.push_str(&format!("     {} {}  {} {}\n", fit(&report.name, 40), fit(&waiting, 24), checked, clock(report.checked)));
    }
    out
}

fn render(office: &Office, live: Option<&HashMap<String, Live>>, now: f64) -> String {
    let mut out = String::new();
    let counts = office.counts();
    let back_room = live.map(|l| l.keys().filter(|id| office.agent(id).is_none()).count());
    out.push_str(&format!(
        "AGENT CONTROL  {}    {} waiting on feedback · {} working · {} to review · {} dormant",
        clock(now),
        counts.waiting,
        counts.working,
        counts.to_review,
        counts.not_working - counts.to_review
    ));
    match back_room {
        Some(n) => out.push_str(&format!(" · {n} in the back room\n")),
        None => out.push_str("\n(roll call unavailable: showing the event log only)\n"),
    }

    out.push_str("\nYOUR DOOR\n");
    let door = office.door();
    if door.is_empty() {
        out.push_str("  Nobody is waiting.\n");
    }
    for agent in door {
        if let State::Waiting { ask } = &agent.state {
            let kind = match (ask.kind, ask.plain_text) {
                (WaitKind::Permission, _) => "PERMISSION",
                (WaitKind::Question, false) => "QUESTION",
                (WaitKind::Question, true) => "QUESTION (ended its turn asking)",
            };
            out.push_str(&format!(
                "  {:>2} {} {}  {} · {}\n",
                agent.desk,
                fit(&agent.name, 6),
                fit(&agent.title, 40),
                kind,
                span(now - agent.since)
            ));
            out.push_str(&format!("        {}\n", ask.text));
            if let Some(raw) = &ask.raw {
                out.push_str(&format!("        $ {raw}\n"));
            }
            for (i, choice) in ask.choices.iter().enumerate() {
                out.push_str(&format!("        {}) {}  {}\n", (b'a' + i as u8) as char, choice.label, choice.note));
            }
        }
    }

    out.push_str("\nDESKS\n");
    if office.desks.is_empty() {
        out.push_str("  Every desk is open. A session takes one the first time it works.\n");
    }
    for agent in office.desks.values() {
        let state = match &agent.state {
            State::Working => format!("working {}  {}", span(now - agent.since), agent.action),
            State::Waiting { .. } => "at your door".to_string(),
            State::NotWorking { summary, stopped_early } => {
                let label = if *stopped_early { "stopped early" } else { "done" };
                match agent.reviewed {
                    None => format!("to review, {label} {}  {}", clock(agent.since), fit(summary, 60).trim_end()),
                    Some(at) => format!("dormant, reviewed {}  {}", clock(at), fit(summary, 60).trim_end()),
                }
            }
        };
        out.push_str(&format!(
            "  {:>2} {} {} {} {}{}\n",
            agent.desk,
            fit(&agent.name, 6),
            fit(&agent.title, 40),
            fit(office.repo_of(&agent.cwd).map_or(agent.project.as_str(), |repo| repo.name.as_str()), 16),
            state,
            tickets(agent)
        ));
    }

    let recent: Vec<_> = office.closed.iter().rev().filter(|c| now - c.closed_at < 86_400.0).take(5).collect();
    if !recent.is_empty() {
        out.push_str("\nCLOSED IN THE LAST DAY\n");
        for closed in recent {
            out.push_str(&format!(
                "     {} {} {}  {}\n",
                fit(&closed.agent.name, 6),
                fit(&closed.agent.title, 40),
                clock(closed.closed_at),
                closed.reason
            ));
        }
    }
    out
}

/// Finds the session at a desk, as the person sees the office right now.
fn session_at(home: &Path, desk: &str) -> Result<Agent, String> {
    let number: u32 = desk.parse().map_err(|_| format!("'{desk}' is not a desk number"))?;
    let (office, _) = current_office(home);
    office.desks.get(&number).cloned().ok_or_else(|| format!("desk {number} is open"))
}

fn run(args: &[String]) -> Result<(), String> {
    let home = home();
    let command = args.first().map(String::as_str).unwrap_or("status");
    match command {
        "status" => {
            let (office, live) = current_office(&home);
            print!("{}{}", render(&office, live.as_ref(), now()), automations(&home, now()));
        }
        "watch" => {
            let mut checked = now();
            let mut live = roll_call();
            loop {
                // The roll call starts a process, so it runs less often than the redraw.
                if now() - checked > 10.0 {
                    checked = now();
                    live = roll_call();
                }
                let mut office = Office::from_records(&load_records(&home));
                if let Some(live) = &live {
                    reconcile(&mut office, live, checked, now());
                }
                print!("\x1b[2J\x1b[H{}{}", render(&office, live.as_ref(), now()), automations(&home, now()));
                std::io::stdout().flush().ok();
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        "backroom" => {
            let (office, live) = current_office(&home);
            let live = live.ok_or("the roll call (claude agents --json) is unavailable")?;
            let mut rows: Vec<&Live> = live.iter().filter(|(id, _)| office.agent(id).is_none()).map(|(_, l)| l).collect();
            rows.sort_by(|a, b| a.cwd.cmp(&b.cwd).then(a.name.cmp(&b.name)));
            println!("BACK ROOM  {} open sessions without a desk", rows.len());
            for row in rows {
                println!("  {} {} {}", fit(&row.name, 24), fit(&row.status, 6), row.cwd);
            }
        }
        "close" => {
            let agent = session_at(&home, args.get(1).ok_or("usage: gc close <desk>")?)?;
            append_app_event(&home, json!({ "kind": "close_out", "session_id": agent.session_id })).map_err(|e| e.to_string())?;
            println!("Closed out {} ({}). Desk {} is open.", agent.name, agent.title, agent.desk);
        }
        "reviewed" | "unreviewed" => {
            let agent = session_at(&home, args.get(1).ok_or("usage: gc reviewed <desk>")?)?;
            if !matches!(agent.state, State::NotWorking { .. }) {
                return Err(format!("{} has not finished, so there is nothing to review yet", agent.name));
            }
            append_app_event(&home, json!({ "kind": command, "session_id": agent.session_id })).map_err(|e| e.to_string())?;
            match command {
                "reviewed" => println!("{} ({}) is reviewed and dormant at desk {}.", agent.name, agent.title, agent.desk),
                _ => println!("{} ({}) is back in your review pile.", agent.name, agent.title),
            }
        }
        "rename" => {
            let agent = session_at(&home, args.get(1).ok_or("usage: gc rename <desk> <title>")?)?;
            let title = args[2..].join(" ");
            if title.trim().is_empty() {
                return Err("usage: gc rename <desk> <title>".to_string());
            }
            append_app_event(&home, json!({ "kind": "rename", "session_id": agent.session_id, "title": title.trim() })).map_err(|e| e.to_string())?;
            println!("Desk {} is now \"{}\".", agent.desk, title.trim());
        }
        "link" | "unlink" => {
            let agent = session_at(&home, args.get(1).ok_or("usage: gc link <desk> <KEY>")?)?;
            let key = args.get(2).ok_or("usage: gc link <desk> <KEY>")?.to_uppercase();
            let kind = if command == "link" { "link_ticket" } else { "unlink_ticket" };
            append_app_event(&home, json!({ "kind": kind, "session_id": agent.session_id, "key": key })).map_err(|e| e.to_string())?;
            println!("{} {key} {} desk {} ({}).", if command == "link" { "Linked" } else { "Unlinked" }, if command == "link" { "to" } else { "from" }, agent.desk, agent.name);
        }
        "json" => {
            let (office, live) = current_office(&home);
            let snapshot = gc_runtime::snapshot(&office, live.as_ref(), now());
            println!("{}", serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?);
        }
        "launch" => {
            let cwd = args.get(1).ok_or("usage: gc launch <folder> <task>")?;
            let task = args[2..].join(" ");
            if task.trim().is_empty() {
                return Err("usage: gc launch <folder> <task>".to_string());
            }
            let folder = std::fs::canonicalize(cwd).map_err(|_| format!("there is no folder at {cwd}"))?;
            gc_runtime::launch_in_vscode(&folder.to_string_lossy(), &task, false).map_err(|e| e.to_string())?;
            println!("VS Code has the task typed in. Press Enter there to start the agent.");
        }
        "jira" => {
            let settings = gc_runtime::load_settings(&home);
            let jira = gc_runtime::jira::Jira::from_settings(&settings)
                .ok_or("Jira is off. Set \"jira_site\" in ~/.ground-control/settings.json and keep ATLASSIAN_EMAIL and ATLASSIAN_API_TOKEN available.")?;
            match jira.projects() {
                Some(keys) => println!("Projects: {}", keys.join(", ")),
                None => return Err("Jira did not answer. Check the site address and the credentials.".to_string()),
            }
            for key in &args[1..] {
                match jira.ticket(&key.to_uppercase()) {
                    Some(ticket) => println!("{}: {} ({}) {}", key.to_uppercase(), ticket.status, ticket.category, ticket.summary),
                    None => println!("{}: not found", key.to_uppercase()),
                }
            }
        }
        "retitle" => {
            // Asks the small model to name every agent's overall work again.
            // A title the person typed is left alone.
            let (office, _) = current_office(&home);
            for agent in office.desks.values().filter(|a| a.title_source != gc_core::TitleSource::Person) {
                match wording::run(&wording::title_job(agent)) {
                    Some(action) => {
                        println!("{}: {}", agent.name, action["title"].as_str().unwrap_or("?"));
                        append_app_event(&home, action).map_err(|e| e.to_string())?;
                    }
                    None => println!("{}: the model call failed, title unchanged", agent.name),
                }
            }
        }
        "wording" => {
            let (office, _) = current_office(&home);
            let jobs = wording::plan(&office, &HashSet::new());
            if jobs.is_empty() {
                println!("No wording is missing.");
            }
            for job in jobs {
                let name = office.agent(&job.session_id).map(|a| a.name.as_str()).unwrap_or("?");
                match wording::run(&job) {
                    Some(action) => {
                        println!("{name} ({:?}): {action}", job.kind);
                        append_app_event(&home, action).map_err(|e| e.to_string())?;
                    }
                    None => println!("{name} ({:?}): the model call failed, nothing changed", job.kind),
                }
            }
        }
        "replay" => {
            let path = args.get(1).ok_or("usage: gc replay <file.jsonl>")?;
            let mut records = Vec::new();
            read_lines(Path::new(path), &mut records);
            if records.is_empty() {
                return Err(format!("no events found in {path}"));
            }
            records.sort_by(|a, b| a.ts().total_cmp(&b.ts()));
            let end = records.last().map(Record::ts).unwrap_or(0.0);
            print!("{}", render(&Office::from_records(&records), None, end));
        }
        "help" | "-h" | "--help" => println!("{USAGE}"),
        other => return Err(format!("unknown command '{other}'\n\n{USAGE}")),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(message) = run(&args) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
