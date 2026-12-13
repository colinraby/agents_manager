//! The office: one list of agents that every surface draws from.
//!
//! `Office::apply` is the whole state model. It is a pure function of the
//! records it has seen, so any moment can be rebuilt by replaying the logs,
//! and recorded events can be used as tests.

use crate::describe::{
    describe_tool, file_of, find_tickets, first_paragraph, last_paragraph, looks_like_question,
    project_of, raw_request, title_from_prompt,
};
use crate::event::{AppAction, Envelope, HookEvent, Record};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

pub const NAMES: [&str; 24] = [
    "Otto", "Ada", "Juno", "Silas", "Wren", "Pax", "Iris", "Milo", "Nova", "Hugo", "Vera", "Remy",
    "Cleo", "Finn", "Luna", "Ezra", "Thea", "Arlo", "Zane", "Lyra", "Nico", "Opal", "Reed", "Sage",
];
pub const ROBOTS: [&str; 6] = ["otto", "ada", "juno", "silas", "wren", "pax"];

/// Claude sends parallel tool calls within milliseconds of each other. A new
/// tool call only counts as "the wait is over" after this long.
const BATCH_GRACE_SECS: f64 = 1.5;
const MAX_FILES: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitKind {
    Question,
    Permission,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub label: String,
    pub note: String,
}

/// What an agent at the door needs from the person.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ask {
    pub kind: WaitKind,
    /// The question, or a plain description of the permission.
    pub text: String,
    /// For a permission: the exact command or file, unparaphrased.
    pub raw: Option<String>,
    pub choices: Vec<Choice>,
    pub tool: Option<String>,
    pub tool_use_id: Option<String>,
    /// True when the turn simply ended on a question, with no answer buttons.
    pub plain_text: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum State {
    Working,
    Waiting { ask: Ask },
    NotWorking { summary: String, stopped_early: bool },
}

impl State {
    fn rank(&self) -> u8 {
        match self {
            State::Working => 0,
            State::Waiting { .. } => 1,
            State::NotWorking { .. } => 2,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Agent {
    pub session_id: String,
    pub desk: u32,
    pub name: String,
    pub robot: String,
    pub title: String,
    /// True until a real title replaces the project name.
    pub title_is_default: bool,
    pub cwd: String,
    pub project: String,
    /// Where the session runs: "VS Code", "Desktop", "Terminal" or the raw value.
    pub surface: String,
    pub launched: f64,
    /// When the current state began.
    pub since: f64,
    pub state: State,
    /// What it is doing right now, in a few words.
    pub action: String,
    pub tickets: Vec<String>,
    pub tool_calls: u32,
    pub files: Vec<String>,
    pub last_event: f64,
    pub last_looked: f64,
}

impl Agent {
    fn set(&mut self, state: State, ts: f64) {
        let new_ask = matches!(state, State::Waiting { .. }) && self.state != state;
        if self.state.rank() != state.rank() || new_ask {
            self.since = ts;
        }
        self.state = state;
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self.state, State::Waiting { .. })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Closed {
    pub agent: Agent,
    pub closed_at: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Counts {
    pub waiting: usize,
    pub working: usize,
    pub not_working: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct Office {
    /// Agents on the floor, by desk number. A desk number is an agent's
    /// identity for as long as it is here; it never depends on sort order.
    pub desks: BTreeMap<u32, Agent>,
    /// Agents that have left, most recent last. Nothing is deleted.
    pub closed: Vec<Closed>,
}

fn surface_of(env: &Envelope) -> String {
    match env.env.get("CLAUDE_CODE_ENTRYPOINT").map(String::as_str) {
        Some("claude-vscode") => "VS Code".to_string(),
        Some(v) if v.contains("desktop") => "Desktop".to_string(),
        Some("cli") => "Terminal".to_string(),
        Some(other) => other.to_string(),
        None => "unknown".to_string(),
    }
}

fn ask_from_questions(input: Option<&Value>, tool_use_id: Option<&str>) -> Ask {
    let questions = input.and_then(|i| i.get("questions")).and_then(Value::as_array);
    let first = questions.and_then(|q| q.first());
    let mut text = first
        .and_then(|q| q.get("question"))
        .and_then(Value::as_str)
        .unwrap_or("A question for you")
        .to_string();
    let extra = questions.map_or(0, |q| q.len().saturating_sub(1));
    if extra > 0 {
        text.push_str(&format!(" (and {extra} more)"));
    }
    let choices = first
        .and_then(|q| q.get("options"))
        .and_then(Value::as_array)
        .map(|options| {
            options
                .iter()
                .map(|o| Choice {
                    label: o.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                    note: o.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    Ask {
        kind: WaitKind::Question,
        text,
        raw: None,
        choices,
        tool: Some("AskUserQuestion".to_string()),
        tool_use_id: tool_use_id.map(str::to_string),
        plain_text: false,
    }
}

/// Does this finished tool call end the wait?
fn resolves(ask: &Ask, event: &HookEvent) -> bool {
    match (ask.tool_use_id.as_deref(), event.str("tool_use_id")) {
        (Some(asked), Some(done)) => asked == done,
        _ => ask.tool.as_deref().map_or(true, |tool| Some(tool) == event.str("tool_name")),
    }
}

impl Office {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_records<'a>(records: impl IntoIterator<Item = &'a Record>) -> Self {
        let mut office = Self::new();
        for record in records {
            office.apply(record);
        }
        office
    }

    pub fn desk_of(&self, session_id: &str) -> Option<u32> {
        self.desks.values().find(|a| a.session_id == session_id).map(|a| a.desk)
    }

    pub fn agent(&self, session_id: &str) -> Option<&Agent> {
        self.desks.values().find(|a| a.session_id == session_id)
    }

    fn agent_mut(&mut self, session_id: &str) -> Option<&mut Agent> {
        self.desks.values_mut().find(|a| a.session_id == session_id)
    }

    /// The line at the door: longest wait first.
    pub fn door(&self) -> Vec<&Agent> {
        let mut line: Vec<&Agent> = self.desks.values().filter(|a| a.is_waiting()).collect();
        line.sort_by(|a, b| a.since.total_cmp(&b.since).then(a.desk.cmp(&b.desk)));
        line
    }

    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for agent in self.desks.values() {
            match agent.state {
                State::Working => counts.working += 1,
                State::Waiting { .. } => counts.waiting += 1,
                State::NotWorking { .. } => counts.not_working += 1,
            }
        }
        counts
    }

    /// Gives a session a desk the first time it works. A session that left
    /// and comes back keeps its name, robot, title and tickets.
    fn seat(&mut self, session_id: &str, env: &Envelope) -> &mut Agent {
        if let Some(desk) = self.desk_of(session_id) {
            return self.desks.get_mut(&desk).expect("desk_of returned an occupied desk");
        }
        let desk = (1u32..).find(|d| !self.desks.contains_key(d)).expect("desk numbers are unbounded");
        let agent = match self.closed.iter().rposition(|c| c.agent.session_id == session_id) {
            Some(index) => {
                let mut agent = self.closed.remove(index).agent;
                agent.desk = desk;
                agent
            }
            None => {
                let free_name = (0..NAMES.len()).find(|i| !self.desks.values().any(|a| a.name == NAMES[*i]));
                let index = free_name.unwrap_or(self.desks.len() % NAMES.len());
                let cwd = env.event.str("cwd").unwrap_or("").to_string();
                let project = project_of(&cwd);
                Agent {
                    session_id: session_id.to_string(),
                    desk,
                    name: NAMES[index].to_string(),
                    robot: ROBOTS[index % ROBOTS.len()].to_string(),
                    title: if project.is_empty() { "New task".to_string() } else { project.clone() },
                    title_is_default: true,
                    cwd,
                    project,
                    surface: surface_of(env),
                    launched: env.ts,
                    since: env.ts,
                    state: State::Working,
                    action: String::new(),
                    tickets: Vec::new(),
                    tool_calls: 0,
                    files: Vec::new(),
                    last_event: env.ts,
                    last_looked: env.ts,
                }
            }
        };
        self.desks.entry(desk).or_insert(agent)
    }

    /// Frees an agent's desk. Returns false if it was not on the floor.
    pub fn close(&mut self, session_id: &str, ts: f64, reason: &str) -> bool {
        match self.desk_of(session_id) {
            Some(desk) => {
                let agent = self.desks.remove(&desk).expect("desk_of returned an occupied desk");
                self.closed.push(Closed { agent, closed_at: ts, reason: reason.to_string() });
                true
            }
            None => false,
        }
    }

    /// For the roll call: Claude Code says this session is idle, but no
    /// "turn ended" event arrived. Treat the turn as over.
    pub fn mark_idle(&mut self, session_id: &str, ts: f64) {
        if let Some(agent) = self.agent_mut(session_id) {
            if matches!(agent.state, State::Working) {
                agent.set(State::NotWorking { summary: String::new(), stopped_early: false }, ts);
                agent.action.clear();
            }
        }
    }

    pub fn apply(&mut self, record: &Record) {
        match record {
            Record::Hook(env) => self.apply_hook(env),
            Record::App(app) => self.apply_app(&app.app, app.ts),
        }
    }

    fn apply_app(&mut self, action: &AppAction, ts: f64) {
        match action {
            AppAction::CloseOut { session_id } => {
                self.close(session_id, ts, "closed out by you");
            }
            AppAction::Rename { session_id, title } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    agent.title = title.clone();
                    agent.title_is_default = false;
                }
            }
            AppAction::LinkTicket { session_id, key } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    if !agent.tickets.contains(key) {
                        agent.tickets.push(key.clone());
                    }
                }
            }
            AppAction::UnlinkTicket { session_id, key } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    agent.tickets.retain(|k| k != key);
                }
            }
            AppAction::Looked { session_id } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    agent.last_looked = ts;
                }
            }
        }
    }

    fn apply_hook(&mut self, env: &Envelope) {
        // Sessions Ground Control starts for itself never become agents.
        if env.env.contains_key("GROUND_CONTROL_INTERNAL") {
            return;
        }
        let event = &env.event;
        let ts = env.ts;
        let session_id = match event.str("session_id") {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => return,
        };
        // Events from inside a subagent carry an agent id. They count as the
        // parent's work and never get a desk of their own.
        let from_subagent = event.str("agent_id").is_some_and(|id| !id.is_empty());
        let tool = event.str("tool_name").unwrap_or("");
        let input = event.get("tool_input");

        match event.name() {
            "UserPromptSubmit" => {
                let prompt = event.str("prompt").unwrap_or("");
                let agent = self.seat(&session_id, env);
                if agent.title_is_default {
                    if let Some(title) = title_from_prompt(prompt) {
                        agent.title = title;
                        agent.title_is_default = false;
                    }
                }
                for key in find_tickets(prompt) {
                    if !agent.tickets.contains(&key) {
                        agent.tickets.push(key);
                    }
                }
                agent.set(State::Working, ts);
                agent.action = "thinking".to_string();
            }
            "PreToolUse" => {
                if from_subagent {
                    if let Some(agent) = self.agent_mut(&session_id) {
                        agent.tool_calls += 1;
                    }
                } else {
                    let agent = self.seat(&session_id, env);
                    agent.tool_calls += 1;
                    if tool == "AskUserQuestion" {
                        agent.set(State::Waiting { ask: ask_from_questions(input, event.str("tool_use_id")) }, ts);
                        agent.action = "asking you a question".to_string();
                    } else {
                        let moved_on = match agent.state {
                            State::Working => false,
                            State::Waiting { .. } => ts - agent.since >= BATCH_GRACE_SECS,
                            State::NotWorking { .. } => true,
                        };
                        if moved_on {
                            agent.set(State::Working, ts);
                        }
                        if matches!(agent.state, State::Working) {
                            agent.action = describe_tool(tool, input);
                        }
                        if let Some(file) = file_of(tool, input) {
                            agent.files.retain(|f| f != &file);
                            agent.files.push(file);
                            if agent.files.len() > MAX_FILES {
                                agent.files.remove(0);
                            }
                        }
                    }
                }
            }
            "PermissionRequest" => {
                let ask = Ask {
                    kind: WaitKind::Permission,
                    text: describe_tool(tool, input),
                    raw: Some(raw_request(tool, input)),
                    choices: Vec::new(),
                    tool: Some(tool.to_string()),
                    tool_use_id: event.str("tool_use_id").map(str::to_string),
                    plain_text: false,
                };
                let agent = self.seat(&session_id, env);
                agent.set(State::Waiting { ask }, ts);
            }
            "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => {
                if let Some(agent) = self.agent_mut(&session_id) {
                    let over = match &agent.state {
                        State::Waiting { ask } => resolves(ask, event),
                        _ => false,
                    };
                    if over {
                        agent.set(State::Working, ts);
                        agent.action = "back at work".to_string();
                    }
                }
            }
            "Elicitation" => {
                let text = event.str("message").unwrap_or("A tool needs input from you").to_string();
                let agent = self.seat(&session_id, env);
                let ask = Ask {
                    kind: WaitKind::Question,
                    text,
                    raw: None,
                    choices: Vec::new(),
                    tool: None,
                    tool_use_id: None,
                    plain_text: false,
                };
                agent.set(State::Waiting { ask }, ts);
            }
            "ElicitationResult" => {
                if let Some(agent) = self.agent_mut(&session_id) {
                    if agent.is_waiting() {
                        agent.set(State::Working, ts);
                    }
                }
            }
            // A fallback for when the primary signal was missed.
            "Notification" => {
                let message = event.str("message").unwrap_or("").to_string();
                if let Some(agent) = self.agent_mut(&session_id) {
                    match (event.str("notification_type"), &agent.state) {
                        (Some("permission_prompt"), State::Working) => {
                            let ask = Ask {
                                kind: WaitKind::Permission,
                                text: if message.is_empty() { "Needs your permission".to_string() } else { message },
                                raw: None,
                                choices: Vec::new(),
                                tool: None,
                                tool_use_id: None,
                                plain_text: false,
                            };
                            agent.set(State::Waiting { ask }, ts);
                        }
                        (Some("idle_prompt"), State::Working) => {
                            agent.set(State::NotWorking { summary: String::new(), stopped_early: false }, ts);
                            agent.action.clear();
                        }
                        _ => {}
                    }
                }
            }
            "Stop" if !from_subagent => {
                let message = event.str("last_assistant_message").unwrap_or("");
                let background = event.get("background_tasks").and_then(Value::as_array).map_or(0, Vec::len);
                if background > 0 {
                    // The turn ended but work it started is still running, and
                    // Claude Code will wake the session when that finishes.
                    if let Some(agent) = self.agent_mut(&session_id) {
                        agent.set(State::Working, ts);
                        agent.action = format!("waiting on {background} background task{}", if background == 1 { "" } else { "s" });
                        agent.last_event = ts;
                    }
                    return;
                }
                if let Some(agent) = self.agent_mut(&session_id) {
                    // A turn that ends on a question is the agent waiting on
                    // you, even though Claude Code calls it finished.
                    if looks_like_question(message) {
                        let ask = Ask {
                            kind: WaitKind::Question,
                            text: last_paragraph(message),
                            raw: None,
                            choices: Vec::new(),
                            tool: None,
                            tool_use_id: None,
                            plain_text: true,
                        };
                        agent.set(State::Waiting { ask }, ts);
                    } else {
                        agent.set(State::NotWorking { summary: first_paragraph(message), stopped_early: false }, ts);
                    }
                    agent.action.clear();
                }
            }
            "StopFailure" if !from_subagent => {
                let summary = event.str("error").or(event.str("message")).unwrap_or("The turn ended on an error").to_string();
                if let Some(agent) = self.agent_mut(&session_id) {
                    agent.set(State::NotWorking { summary, stopped_early: true }, ts);
                    agent.action.clear();
                }
            }
            // An agent leaves its desk when its session closes.
            "SessionEnd" => {
                let reason = event.str("reason").unwrap_or("other");
                self.close(&session_id, ts, &format!("session closed ({reason})"));
            }
            _ => {}
        }

        if let Some(agent) = self.agent_mut(&session_id) {
            agent.last_event = ts;
        }
    }
}
