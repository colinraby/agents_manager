//! What the engine needs from the machine: the event logs, Claude Code's
//! roll call, and a way to bring a session to the front. The terminal view
//! and the app both build on this.

pub mod automations;
pub mod jira;
pub mod recurring;
pub mod repos;
pub mod wording;

use gc_core::{Agent, Office, Record};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// Sessions Agent Control starts for itself carry this, so they are never
/// shown as agents.
pub const INTERNAL_MARK: &str = "GROUND_CONTROL_INTERNAL";

/// How long an agent may be silent before the roll call is believed over
/// the event log.
const SETTLE_SECS: f64 = 10.0;
const RECENT_DAYS: usize = 3;

/// Choices the person can change, kept in `settings.json` beside the logs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Let the small model write titles, result lines and phrasing.
    pub wording: bool,
    /// When opening an agent, also ask VS Code to select its session tab.
    /// Off until that link is verified not to start a second copy.
    pub select_session: bool,
    /// The Jira site to read ticket status from, such as
    /// `https://example.atlassian.net`. Leave unset to keep Jira off.
    pub jira_site: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { wording: true, select_session: false, jira_site: None }
    }
}

pub fn load_settings(home: &Path) -> Settings {
    fs::read_to_string(home.join("settings.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Where Agent Control keeps its files. `GC_HOME` overrides the default.
pub fn home_dir() -> PathBuf {
    match std::env::var_os("GC_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".ground-control"),
    }
}

fn log_files(home: &Path) -> Vec<PathBuf> {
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
    // Capture files are one per day. Agents on the floor are recent, so only
    // the last few days are replayed.
    let keep = files.len().saturating_sub(RECENT_DAYS);
    let mut files = files.split_off(keep);
    files.push(home.join("app-events.jsonl"));
    files
}

/// How many daily capture files are kept on disk.
const KEEP_CAPTURE_DAYS: usize = 14;

/// Deletes capture files older than the last two weeks. They hold prompts
/// and file contents, so they are not kept longer than they are useful.
pub fn prune_captures(home: &Path) {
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
    let extra = files.len().saturating_sub(KEEP_CAPTURE_DAYS);
    for old in files.into_iter().take(extra) {
        let _ = fs::remove_file(old);
    }
}

pub fn read_lines(path: &Path, into: &mut Vec<Record>) {
    if let Ok(text) = fs::read_to_string(path) {
        into.extend(text.lines().filter_map(Record::parse));
    }
}

/// Every record in the logs, oldest first.
pub fn load_records(home: &Path) -> Vec<Record> {
    let mut records = Vec::new();
    for file in log_files(home) {
        read_lines(&file, &mut records);
    }
    records.sort_by(|a, b| a.ts().total_cmp(&b.ts()));
    records
}

/// Follows the logs, returning only what was appended since the last poll.
#[derive(Default)]
pub struct LogTail {
    offsets: HashMap<PathBuf, u64>,
}

impl LogTail {
    pub fn poll(&mut self, home: &Path) -> Vec<Record> {
        let mut records = Vec::new();
        for file in log_files(home) {
            let Ok(mut handle) = fs::File::open(&file) else { continue };
            let length = handle.metadata().map(|m| m.len()).unwrap_or(0);
            let mut offset = self.offsets.get(&file).copied().unwrap_or(0);
            if length < offset {
                offset = 0; // the file was replaced
            }
            if length == offset {
                continue;
            }
            let mut bytes = Vec::new();
            if handle.seek(SeekFrom::Start(offset)).is_err() || handle.read_to_end(&mut bytes).is_err() {
                continue;
            }
            // A line still being written is left for the next poll.
            let Some(last_newline) = bytes.iter().rposition(|b| *b == b'\n') else { continue };
            let text = String::from_utf8_lossy(&bytes[..=last_newline]);
            records.extend(text.lines().filter_map(Record::parse));
            self.offsets.insert(file, offset + last_newline as u64 + 1);
        }
        records.sort_by(|a, b| a.ts().total_cmp(&b.ts()));
        records
    }
}

/// An app started from the Finder gets a bare PATH. This asks the person's
/// login shell for theirs once, so `claude` and `node` can be found.
fn user_path() -> &'static str {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(|| {
        let inherited = std::env::var("PATH").unwrap_or_default();
        let from_shell = Command::new("/bin/zsh")
            .args(["-lic", "printf '\\n%s' \"$PATH\""])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .and_then(|text| text.lines().last().map(str::to_string))
            .filter(|path| path.contains('/'));
        match from_shell {
            Some(path) if inherited.is_empty() => path,
            Some(path) => format!("{path}:{inherited}"),
            None => inherited,
        }
    })
}

/// A `claude` command that will not show up in the office.
pub fn claude_command() -> Command {
    let mut command = Command::new("claude");
    command.env("PATH", user_path()).env(INTERNAL_MARK, "1").stdin(Stdio::null());
    command
}

/// One live Claude Code session, as Claude Code itself lists it.
#[derive(Debug, Clone, Serialize)]
pub struct Live {
    pub status: String,
    pub name: String,
    pub cwd: String,
}

/// Claude Code's own list of live sessions: the supported way to ask who is
/// still running without reading transcripts.
pub fn roll_call() -> Option<HashMap<String, Live>> {
    let output = claude_command().args(["agents", "--json"]).stderr(Stdio::null()).output().ok()?;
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
///
/// `taken_at` is when the roll call was started. Only agents that were
/// already seated and quiet before then are judged by it, so a list that is
/// a few seconds old can never close an agent that has just started.
pub fn reconcile(office: &mut Office, live: &HashMap<String, Live>, taken_at: f64, now: f64) {
    let settled: Vec<(String, bool, bool)> = office
        .desks
        .values()
        .filter(|a| a.launched < taken_at && taken_at - a.last_event > SETTLE_SECS)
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

/// Records something only the person decides, such as a close-out.
pub fn append_app_event(home: &Path, action: Value) -> std::io::Result<()> {
    fs::create_dir_all(home)?;
    let line = json!({ "ts": now(), "app": action }).to_string();
    let mut file = fs::OpenOptions::new().create(true).append(true).open(home.join("app-events.jsonl"))?;
    writeln!(file, "{line}")
}

/// Brings up the VS Code window for a folder, opening one if there is none.
///
/// This goes through VS Code's own command-line tool, which ships inside the
/// app. `open -a` was tried first and did not reliably raise or create the
/// folder's window, which sent a launch link to whichever window was last
/// active.
fn show_folder_in_vscode(cwd: &str) -> std::io::Result<()> {
    let bundled = [
        PathBuf::from("/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code"),
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join("Applications/Visual Studio Code.app/Contents/Resources/app/bin/code"),
    ];
    match bundled.iter().find(|path| path.exists()) {
        Some(cli) => Command::new(cli)
            .arg(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|_| ()),
        None => Command::new("/usr/bin/open").args(["-a", "Visual Studio Code", cwd]).status().map(|_| ()),
    }
}

/// Brings an agent's session to the front.
///
/// For VS Code this raises the window that has the agent's project open.
/// Going further and selecting the exact session tab uses the extension's
/// link, which is only sent when `select_session` is true: whether that link
/// reuses an open tab or starts a second copy of a live session has not been
/// verified yet, and two copies of one session can lose messages.
pub fn open_session(agent: &Agent, select_session: bool) -> std::io::Result<()> {
    let open = |args: &[&str]| Command::new("/usr/bin/open").args(args).status().map(|_| ());
    match agent.surface.as_str() {
        "Desktop" => open(&["-a", "Claude"]),
        "Terminal" => open(&["-a", "Terminal"]),
        _ => {
            if !agent.cwd.is_empty() {
                show_folder_in_vscode(&agent.cwd)?;
            }
            if select_session {
                std::thread::sleep(std::time::Duration::from_millis(700));
                open(&[&format!("vscode://anthropic.claude-code/open?session={}", agent.session_id)])?;
            }
            Ok(())
        }
    }
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// The longest task text put into a launch link.
const MAX_LAUNCH_CHARS: usize = 6000;

/// Starts a new agent the way the person chose: VS Code opens the project
/// with the task typed in, and they press Enter there. Nothing is sent on
/// their behalf.
///
/// `window_is_open` says whether VS Code already has this folder open. A new
/// window needs longer before it can take the link. The first time a window
/// receives the link, VS Code asks the person to allow it.
pub fn launch_in_vscode(cwd: &str, task: &str, window_is_open: bool) -> std::io::Result<()> {
    let open = |args: &[&str]| Command::new("/usr/bin/open").args(args).status().map(|_| ());
    // VS Code hands a link to its last active window, so the project's
    // window has to be in front before the link is sent.
    show_folder_in_vscode(cwd)?;
    std::thread::sleep(std::time::Duration::from_millis(if window_is_open { 1500 } else { 5000 }));
    let task: String = task.chars().take(MAX_LAUNCH_CHARS).collect();
    open(&[&format!("vscode://anthropic.claude-code/open?prompt={}", percent_encode(&task))])
}

/// Everything a surface needs to draw, as one JSON value.
pub fn snapshot(office: &Office, live: Option<&HashMap<String, Live>>, now: f64) -> Value {
    let door: Vec<&str> = office.door().iter().map(|a| a.session_id.as_str()).collect();
    let review: Vec<&str> = office.to_review().iter().map(|a| a.session_id.as_str()).collect();
    let mut back_room: Vec<&Live> = live
        .map(|l| l.iter().filter(|(id, _)| office.agent(id).is_none()).map(|(_, v)| v).collect())
        .unwrap_or_default();
    back_room.sort_by(|a, b| a.cwd.cmp(&b.cwd).then(a.name.cmp(&b.name)));
    let closed: Vec<_> = office.closed.iter().rev().filter(|c| now - c.closed_at < 86_400.0).take(20).collect();
    json!({
        "now": now,
        "counts": office.counts(),
        "desks": office
            .desks
            .values()
            .map(|agent| {
                let mut value = serde_json::to_value(agent).unwrap_or(Value::Null);
                value["tickets_done"] = json!(office.tickets_done(agent));
                // The project the agent works in. Until the app has looked
                // the folder up, the folder's own name stands in.
                value["repo"] = match office.repo_of(&agent.cwd) {
                    Some(repo) => json!({
                        "root": repo.root,
                        "name": repo.name,
                        "color": repo.color % repos::COLORS,
                        "order": office.repos.iter().position(|r| r.root == repo.root),
                    }),
                    None => json!({ "root": agent.cwd, "name": agent.project, "color": Value::Null, "order": Value::Null }),
                };
                value
            })
            .collect::<Vec<_>>(),
        "tickets": office.tickets,
        "projects": office.projects,
        // Every project seen so far, including ones with no agent right now.
        "repos": office.repos,
        "door": door,
        // Finished work waiting for review, oldest first.
        "review": review,
        "back_room": back_room,
        "roll_call": live.is_some(),
        "closed": closed,
    })
}
