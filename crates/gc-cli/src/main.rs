//! `gc`: Ground Control in the terminal.
//!
//! Proves the engine against live sessions before any window exists, and
//! stays useful afterwards for replaying logs.

use chrono::{Local, TimeZone};
use gc_core::{Agent, Office, Record, State, WaitKind};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const USAGE: &str = "gc, Ground Control in the terminal

  gc                      show the office now
  gc watch                keep showing it, refreshed every second
  gc backroom             list open sessions that have no desk
  gc close <desk>         close an agent out
  gc rename <desk> <title>
  gc link <desk> <KEY>    link a Jira ticket (gc unlink to remove)
  gc json                 print the office as JSON
  gc replay <file.jsonl>  show the office a log file produces

Logs are read from ~/.ground-control (set GC_HOME to change).";

/// How long an agent may be silent before the roll call is believed over
/// the event log.
const SETTLE_SECS: f64 = 10.0;

fn home() -> PathBuf {
    match std::env::var_os("GC_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".ground-control"),
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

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

fn read_lines(path: &Path, into: &mut Vec<Record>) {
    if let Ok(text) = fs::read_to_string(path) {
        into.extend(text.lines().filter_map(Record::parse));
    }
}

fn load_records(home: &Path) -> Vec<Record> {
    let mut files: Vec<PathBuf> = fs::read_dir(home.join("capture"))
        .map(|dir| {
            dir.filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|p| {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    name.starts_with("events-") && name.ends_with(".jsonl")
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files.push(home.join("app-events.jsonl"));
    let mut records = Vec::new();
    for file in &files {
        read_lines(file, &mut records);
    }
    records.sort_by(|a, b| a.ts().total_cmp(&b.ts()));
    records
}

struct Live {
    status: String,
    name: String,
    cwd: String,
}

/// Claude Code's own list of live sessions: the supported way to ask who is
/// still running without reading transcripts.
fn roll_call() -> Option<HashMap<String, Live>> {
    let output = Command::new("claude")
        .args(["agents", "--json"])
        .env("GROUND_CONTROL_INTERNAL", "1")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let sessions: Vec<Value> = serde_json::from_slice(&output.stdout).ok()?;
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).unwrap_or("").to_string();
    Some(
        sessions
            .iter()
            .filter_map(|s| {
                let id = s.get("sessionId")?.as_str()?.to_string();
                Some((id, Live { status: text(s, "status"), name: text(s, "name"), cwd: text(s, "cwd") }))
            })
            .collect(),
    )
}

/// Brings the office in line with the roll call: a session that is gone has
/// left its desk, and one Claude Code calls idle has finished its turn.
fn reconcile(office: &mut Office, live: &HashMap<String, Live>, now: f64) {
    let settled: Vec<(String, bool, bool)> = office
        .desks
        .values()
        .filter(|a| now - a.last_event > SETTLE_SECS)
        .map(|a| {
            let entry = live.get(&a.session_id);
            (a.session_id.clone(), entry.is_none(), entry.is_some_and(|l| l.status == "idle"))
        })
        .collect();
    for (session_id, gone, idle) in settled {
        if gone {
            office.close(&session_id, now, "session closed (no longer running)");
        } else if idle {
            office.mark_idle(&session_id, now);
        }
    }
}

fn current_office(home: &Path) -> (Office, Option<HashMap<String, Live>>) {
    let mut office = Office::from_records(&load_records(home));
    let live = roll_call();
    if let Some(live) = &live {
        reconcile(&mut office, live, now());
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

fn render(office: &Office, live: Option<&HashMap<String, Live>>, now: f64) -> String {
    let mut out = String::new();
    let counts = office.counts();
    let back_room = live.map(|l| l.keys().filter(|id| office.agent(id).is_none()).count());
    out.push_str(&format!(
        "GROUND CONTROL  {}    {} waiting on feedback · {} working · {} not working",
        clock(now),
        counts.waiting,
        counts.working,
        counts.not_working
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
                format!("not working, {label} {}  {}", clock(agent.since), fit(summary, 60).trim_end())
            }
        };
        out.push_str(&format!(
            "  {:>2} {} {} {} {}{}\n",
            agent.desk,
            fit(&agent.name, 6),
            fit(&agent.title, 40),
            fit(&agent.project, 16),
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

fn append_app_event(home: &Path, action: Value) -> std::io::Result<()> {
    fs::create_dir_all(home)?;
    let line = json!({ "ts": now(), "app": action }).to_string();
    let mut file = fs::OpenOptions::new().create(true).append(true).open(home.join("app-events.jsonl"))?;
    writeln!(file, "{line}")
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
            print!("{}", render(&office, live.as_ref(), now()));
        }
        "watch" => {
            let mut live = roll_call();
            let mut checked = now();
            loop {
                // The roll call starts a process, so it runs less often than the redraw.
                if now() - checked > 10.0 {
                    live = roll_call();
                    checked = now();
                }
                let mut office = Office::from_records(&load_records(&home));
                if let Some(live) = &live {
                    reconcile(&mut office, live, now());
                }
                print!("\x1b[2J\x1b[H{}", render(&office, live.as_ref(), now()));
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
            let (office, _) = current_office(&home);
            println!("{}", serde_json::to_string_pretty(&office).map_err(|e| e.to_string())?);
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
