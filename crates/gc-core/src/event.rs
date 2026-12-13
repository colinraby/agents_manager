//! Records the engine consumes.
//!
//! Two kinds of line share the logs. A hook record is what Claude Code
//! reported, wrapped by the hook helper with a timestamp and a little
//! environment. An app record is something only the person decides, such as
//! closing an agent out.

use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;

/// A Claude Code hook payload. Kept as raw JSON because the payload shape
/// changes between Claude Code versions; one unexpected field type must not
/// make the engine drop an event.
#[derive(Debug, Clone, Deserialize)]
#[serde(transparent)]
pub struct HookEvent(pub Value);

impl HookEvent {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }
    pub fn name(&self) -> &str {
        self.str("hook_event_name").unwrap_or("")
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Envelope {
    pub ts: f64,
    #[serde(default)]
    pub env: HashMap<String, String>,
    pub event: HookEvent,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AppAction {
    CloseOut { session_id: String },
    Rename { session_id: String, title: String },
    LinkTicket {
        session_id: String,
        key: String,
        /// True when the app found the key itself, for example in a branch
        /// name. An automatic link never undoes a ticket the person unlinked.
        #[serde(default)]
        auto: bool,
    },
    UnlinkTicket { session_id: String, key: String },
    Looked { session_id: String },
    /// The person has looked at what a finished agent produced.
    Reviewed { session_id: String },
    /// The person wants a result back in their review pile.
    Unreviewed { session_id: String },
    /// The project a folder belongs to, as the app found it on disk: the
    /// repository the folder is in, a name for it, and its colour.
    Repo {
        cwd: String,
        root: String,
        name: String,
        #[serde(default)]
        color: u32,
    },
    /// The person's own name for a project.
    NameRepo { root: String, name: String },
    /// The colour the person chose for a project.
    ColorRepo { root: String, color: u32 },
    /// The Jira projects that exist. Once known, only keys from these
    /// projects count as tickets.
    Projects { keys: Vec<String> },
    /// What Jira says about one ticket.
    Ticket {
        key: String,
        #[serde(default)]
        summary: String,
        #[serde(default)]
        status: String,
        /// Jira's status category: "new", "indeterminate" or "done".
        #[serde(default)]
        category: String,
    },
    /// Wording written by the small model. It never changes which desk an
    /// agent has, and it is dropped if the agent has moved on.
    Wording {
        session_id: String,
        /// The turn (by its end time) this wording describes, if any.
        #[serde(default)]
        turn: Option<f64>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        result: Option<String>,
        #[serde(default)]
        needs_reply: Option<bool>,
        #[serde(default)]
        question: Option<String>,
        /// A permission request as the agent would say it.
        #[serde(default)]
        said: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct AppEnvelope {
    pub ts: f64,
    pub app: AppAction,
}

#[derive(Debug, Clone)]
pub enum Record {
    Hook(Envelope),
    App(AppEnvelope),
}

impl Record {
    /// Parses one log line. Lines that are neither kind are skipped.
    pub fn parse(line: &str) -> Option<Record> {
        let value: Value = serde_json::from_str(line.trim()).ok()?;
        if value.get("app").is_some() {
            serde_json::from_value(value).ok().map(Record::App)
        } else if value.get("event").is_some() {
            serde_json::from_value(value).ok().map(Record::Hook)
        } else {
            None
        }
    }

    pub fn ts(&self) -> f64 {
        match self {
            Record::Hook(e) => e.ts,
            Record::App(a) => a.ts,
        }
    }
}
