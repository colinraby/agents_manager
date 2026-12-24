//! The office: one list of agents that every surface draws from.
//!
//! `Office::apply` is the whole state model. It is a pure function of the
//! records it has seen, so any moment can be rebuilt by replaying the logs,
//! and recorded events can be used as tests.

use crate::describe::{
    clip, describe_tool, file_of, find_tickets, first_paragraph, last_paragraph, looks_like_question,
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
const MAX_NOTES: usize = 40;
const MAX_ACTIONS: usize = 20;
const MAX_REQUESTS: usize = 6;
const MAX_REQUEST_CHARS: usize = 400;
const MAX_PROMPT_CHARS: usize = 1500;
const MAX_MESSAGE_CHARS: usize = 3000;
/// Why an agent is off the floor when the person closed it out by hand.
const CLOSED_OUT: &str = "closed out by you";

/// Where an agent's title came from. A better source replaces a worse one,
/// and nothing replaces a title the person typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleSource {
    /// The project folder's name.
    Default,
    /// The first line of the first prompt.
    Prompt,
    /// Written by the small model.
    Model,
    /// Typed by the person.
    Person,
}

/// What Jira says about a ticket.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ticket {
    pub summary: String,
    pub status: String,
    /// "new", "indeterminate" or "done".
    pub category: String,
}

/// Something the agent said along the way, in its own words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub ts: f64,
    pub text: String,
}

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
    /// The same thing as the agent would say it at your desk, written by the
    /// small model. Shown above `raw`, never instead of it.
    pub said: Option<String>,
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
    pub title_source: TitleSource,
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
    /// Tickets the person removed by hand. They are not linked again
    /// automatically.
    pub unlinked: Vec<String>,
    pub tool_calls: u32,
    pub files: Vec<String>,
    pub last_event: f64,
    pub last_looked: f64,
    /// The first thing the person asked for. Input for a better title.
    pub first_prompt: String,
    /// The latest things the person asked this agent, oldest first. A title
    /// names the whole piece of work, so it is written from these together.
    pub requests: Vec<String>,
    /// The last few things the agent did, oldest first.
    pub actions: Vec<Note>,
    /// What the agent said when its last turn ended.
    pub last_message: String,
    /// When the last turn ended. Wording for a turn only applies while this
    /// still matches.
    pub turn_ended: Option<f64>,
    /// The turn the small model has already described, so it is asked once.
    pub worded_turn: Option<f64>,
    pub notes: Vec<Note>,
    /// When the person marked the agent's last result as reviewed. A
    /// finished agent waits for review until then, and is dormant after.
    /// It is cleared whenever the agent's state changes, so every new
    /// result starts unreviewed.
    pub reviewed: Option<f64>,
}

impl Agent {
    fn set(&mut self, state: State, ts: f64) {
        let new_ask = matches!(state, State::Waiting { .. }) && self.state != state;
        if self.state.rank() != state.rank() || new_ask {
            self.since = ts;
        }
        if self.state.rank() != state.rank() {
            self.reviewed = None;
        }
        self.state = state;
    }

    /// True when the agent has finished and its result still waits for the
    /// person's review.
    pub fn needs_review(&self) -> bool {
        matches!(self.state, State::NotWorking { .. }) && self.reviewed.is_none()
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
    /// Every agent that has finished its turn, reviewed or not.
    pub not_working: usize,
    /// Of those, how many still wait for the person's review. The rest are
    /// dormant.
    pub to_review: usize,
}

/// A project agents work in: one repository, or a plain folder. Several
/// agents can share one, and a worktree counts as its repository.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Repo {
    /// The repository's top folder. This is the project's identity.
    pub root: String,
    pub name: String,
    /// Which of the project colours it wears. The surfaces own the palette.
    pub color: u32,
    /// True once the person has typed a name. Their name is never replaced.
    pub named: bool,
    /// True once the person has picked the colour. It is then kept for this
    /// project and not handed to a new one.
    pub color_chosen: bool,
}

#[derive(Debug, Default, Serialize)]
pub struct Office {
    /// Agents on the floor, by desk number. A desk number is an agent's
    /// identity for as long as it is here; it never depends on sort order.
    pub desks: BTreeMap<u32, Agent>,
    /// Agents that have left, most recent last. Nothing is deleted.
    pub closed: Vec<Closed>,
    /// What Jira last said about each linked ticket.
    pub tickets: BTreeMap<String, Ticket>,
    /// The Jira projects that exist, once known.
    pub projects: Option<Vec<String>>,
    /// The projects seen so far, in the order they first appeared. The
    /// order is kept so a project stays in the same place on every surface.
    pub repos: Vec<Repo>,
    /// Which project each working folder belongs to, by its root.
    pub folders: BTreeMap<String, String>,
}

fn is_in_projects(ticket: &str, projects: &[String]) -> bool {
    ticket.split('-').next().is_some_and(|prefix| projects.iter().any(|p| p == prefix))
}

impl Office {
    /// The project a working folder belongs to, once the app has looked.
    pub fn repo_of(&self, cwd: &str) -> Option<&Repo> {
        let root = self.folders.get(cwd)?;
        self.repos.iter().find(|repo| repo.root == *root)
    }

    /// True when the agent has tickets and Jira says every one is done.
    pub fn tickets_done(&self, agent: &Agent) -> bool {
        !agent.tickets.is_empty()
            && agent.tickets.iter().all(|key| self.tickets.get(key).is_some_and(|t| t.category == "done"))
    }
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
        said: None,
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

    /// Finished work waiting for the person's review: oldest first.
    pub fn to_review(&self) -> Vec<&Agent> {
        let mut pile: Vec<&Agent> = self.desks.values().filter(|a| a.needs_review()).collect();
        pile.sort_by(|a, b| a.since.total_cmp(&b.since).then(a.desk.cmp(&b.desk)));
        pile
    }

    pub fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        for agent in self.desks.values() {
            match agent.state {
                State::Working => counts.working += 1,
                State::Waiting { .. } => counts.waiting += 1,
                State::NotWorking { .. } => {
                    counts.not_working += 1;
                    if agent.reviewed.is_none() {
                        counts.to_review += 1;
                    }
                }
            }
        }
        counts
    }

    /// The lowest desk number nobody is sitting at.
    fn free_desk(&self) -> u32 {
        (1u32..).find(|d| !self.desks.contains_key(d)).expect("desk numbers are unbounded")
    }

    /// The first name nobody on the floor is using, as a place in `NAMES`.
    /// Names only repeat once every one of them is taken.
    fn free_name(&self) -> usize {
        (0..NAMES.len())
            .find(|i| !self.desks.values().any(|a| a.name == NAMES[*i]))
            .unwrap_or(self.desks.len() % NAMES.len())
    }

    /// Takes an agent that left out of the closed list, ready for a desk.
    /// It keeps its title and tickets. It keeps its name and robot too,
    /// unless an agent on the floor took the name while it was away: then it
    /// gets a free one, so two agents are never called the same.
    fn bring_back(&mut self, index: usize) -> Agent {
        let mut agent = self.closed.remove(index).agent;
        agent.desk = self.free_desk();
        if self.desks.values().any(|a| a.name == agent.name) {
            let free = self.free_name();
            agent.name = NAMES[free].to_string();
            agent.robot = ROBOTS[free % ROBOTS.len()].to_string();
        }
        agent
    }

    /// Gives a session a desk the first time it works. A session that left
    /// and comes back is the same agent: see `bring_back`.
    fn seat(&mut self, session_id: &str, env: &Envelope) -> &mut Agent {
        if let Some(desk) = self.desk_of(session_id) {
            return self.desks.get_mut(&desk).expect("desk_of returned an occupied desk");
        }
        let agent = match self.closed.iter().rposition(|c| c.agent.session_id == session_id) {
            Some(index) => self.bring_back(index),
            None => {
                let index = self.free_name();
                let cwd = env.event.str("cwd").unwrap_or("").to_string();
                let project = project_of(&cwd);
                Agent {
                    session_id: session_id.to_string(),
                    desk: self.free_desk(),
                    name: NAMES[index].to_string(),
                    robot: ROBOTS[index % ROBOTS.len()].to_string(),
                    title: if project.is_empty() { "New task".to_string() } else { project.clone() },
                    title_source: TitleSource::Default,
                    cwd,
                    project,
                    surface: surface_of(env),
                    launched: env.ts,
                    since: env.ts,
                    state: State::Working,
                    action: String::new(),
                    tickets: Vec::new(),
                    unlinked: Vec::new(),
                    tool_calls: 0,
                    files: Vec::new(),
                    last_event: env.ts,
                    last_looked: env.ts,
                    first_prompt: String::new(),
                    requests: Vec::new(),
                    actions: Vec::new(),
                    last_message: String::new(),
                    turn_ended: None,
                    worded_turn: None,
                    notes: Vec::new(),
                    reviewed: None,
                }
            }
        };
        self.desks.entry(agent.desk).or_insert(agent)
    }

    /// Puts an agent back at a desk when its session starts again after
    /// ending by itself: the app it runs in restarted, or its window
    /// reloaded. It comes back as it was, so a result still waits for review
    /// and a dormant agent stays dormant. An agent the person closed out
    /// stays closed until it works again.
    fn come_back(&mut self, session_id: &str, ts: f64) {
        if self.desk_of(session_id).is_some() {
            return;
        }
        let Some(index) = self.closed.iter().rposition(|c| c.agent.session_id == session_id) else { return };
        if self.closed[index].reason == CLOSED_OUT {
            return;
        }
        let mut agent = self.bring_back(index);
        // A turn that was running did not survive the restart, and neither
        // did a permission prompt or a set of answer buttons. A question the
        // turn ended on is still waiting for its answer.
        let cut_off = match &agent.state {
            State::Working => true,
            State::Waiting { ask } => !ask.plain_text,
            State::NotWorking { .. } => false,
        };
        if cut_off {
            let summary = "The session restarted before this turn finished.".to_string();
            agent.set(State::NotWorking { summary, stopped_early: true }, ts);
            agent.action.clear();
        }
        self.desks.insert(agent.desk, agent);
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
                self.close(session_id, ts, CLOSED_OUT);
            }
            AppAction::Rename { session_id, title } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    agent.title = title.clone();
                    agent.title_source = TitleSource::Person;
                }
            }
            AppAction::LinkTicket { session_id, key, auto } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    if *auto && agent.unlinked.contains(key) {
                        return;
                    }
                    agent.unlinked.retain(|k| k != key);
                    if !agent.tickets.contains(key) {
                        agent.tickets.push(key.clone());
                    }
                }
            }
            AppAction::UnlinkTicket { session_id, key } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    agent.tickets.retain(|k| k != key);
                    if !agent.unlinked.contains(key) {
                        agent.unlinked.push(key.clone());
                    }
                }
            }
            AppAction::Repo { cwd, root, name, color } => {
                self.folders.insert(cwd.clone(), root.clone());
                if !self.repos.iter().any(|repo| repo.root == *root) {
                    self.repos.push(Repo { root: root.clone(), name: clip(name, 40), color: *color, named: false, color_chosen: false });
                }
            }
            AppAction::NameRepo { root, name } => {
                let name = clip(name, 40);
                if let Some(repo) = self.repos.iter_mut().find(|repo| repo.root == *root).filter(|_| !name.is_empty()) {
                    repo.name = name;
                    repo.named = true;
                }
            }
            AppAction::ColorRepo { root, color } => {
                let Some(at) = self.repos.iter().position(|repo| repo.root == *root) else { return };
                let old = self.repos[at].color;
                // A project already wearing this colour swaps with it, so
                // two projects never end up looking the same. One whose
                // colour the person also chose keeps it.
                for other in self.repos.iter_mut().filter(|r| r.root != *root && r.color == *color && !r.color_chosen) {
                    other.color = old;
                }
                self.repos[at].color = *color;
                self.repos[at].color_chosen = true;
            }
            AppAction::Projects { keys } => {
                // Anything picked up from a prompt that is not a real project
                // was never a ticket.
                for agent in self.desks.values_mut() {
                    agent.tickets.retain(|ticket| is_in_projects(ticket, keys));
                }
                self.projects = Some(keys.clone());
            }
            AppAction::Ticket { key, summary, status, category } => {
                self.tickets.insert(
                    key.clone(),
                    Ticket { summary: summary.clone(), status: status.clone(), category: category.clone() },
                );
            }
            AppAction::Reviewed { session_id } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    if matches!(agent.state, State::NotWorking { .. }) {
                        agent.reviewed = Some(ts);
                    }
                }
            }
            AppAction::Unreviewed { session_id } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    agent.reviewed = None;
                }
            }
            AppAction::Looked { session_id } => {
                if let Some(agent) = self.agent_mut(session_id) {
                    agent.last_looked = ts;
                }
            }
            AppAction::Wording { session_id, turn, title, result, needs_reply, question, said } => {
                let Some(agent) = self.agent_mut(session_id) else { return };
                if let Some(title) = title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                    // The model may refine its own title as the work becomes
                    // clearer. Only a title the person typed is final.
                    if agent.title_source <= TitleSource::Model {
                        agent.title = clip(title, 64);
                        agent.title_source = TitleSource::Model;
                    }
                }
                // Wording about a turn or a request is dropped if the agent
                // has moved on since it was asked for.
                if turn.is_some() && *turn != agent.turn_ended {
                    return;
                }
                if let (Some(said), State::Waiting { ask }) = (said, &mut agent.state) {
                    if !ask.plain_text && !said.trim().is_empty() {
                        ask.said = Some(clip(said, 240));
                    }
                }
                let Some(turn_ts) = *turn else { return };
                agent.worded_turn = Some(turn_ts);
                let result = result.as_deref().map(str::trim).unwrap_or("");
                let question = question.as_deref().map(str::trim).unwrap_or("");
                match (&mut agent.state, needs_reply) {
                    // The quick local check said finished; the model says it is asking.
                    (State::NotWorking { stopped_early: false, .. }, Some(true)) if !question.is_empty() => {
                        let ask = Ask {
                            kind: WaitKind::Question,
                            text: clip(question, 280),
                            raw: None,
                            said: None,
                            choices: Vec::new(),
                            tool: None,
                            tool_use_id: None,
                            plain_text: true,
                        };
                        agent.state = State::Waiting { ask };
                        agent.since = turn_ts;
                        agent.reviewed = None;
                    }
                    // The local check saw a question mark; the model says it is done.
                    (State::Waiting { ask }, Some(false)) if ask.plain_text => {
                        let summary = if result.is_empty() { first_paragraph(&agent.last_message) } else { clip(result, 220) };
                        agent.state = State::NotWorking { summary, stopped_early: false };
                        agent.since = turn_ts;
                        agent.reviewed = None;
                    }
                    (State::Waiting { ask }, _) if ask.plain_text && !question.is_empty() => {
                        ask.text = clip(question, 280);
                    }
                    (State::NotWorking { summary, .. }, _) if !result.is_empty() => {
                        *summary = clip(result, 220);
                    }
                    _ => {}
                }
            }
        }
    }

    fn apply_hook(&mut self, env: &Envelope) {
        // Sessions Agent Control starts for itself never become agents.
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
                let projects = self.projects.clone();
                let agent = self.seat(&session_id, env);
                if let Some(title) = title_from_prompt(prompt) {
                    // Only a prompt the person typed reaches here.
                    if agent.first_prompt.is_empty() {
                        agent.first_prompt = clip(prompt, MAX_PROMPT_CHARS);
                    }
                    agent.requests.push(clip(prompt, MAX_REQUEST_CHARS));
                    if agent.requests.len() > MAX_REQUESTS {
                        agent.requests.remove(0);
                    }
                    if agent.title_source == TitleSource::Default {
                        agent.title = title;
                        agent.title_source = TitleSource::Prompt;
                    }
                }
                for key in find_tickets(prompt) {
                    let real = projects.as_ref().map_or(true, |keys| is_in_projects(&key, keys));
                    if real && !agent.tickets.contains(&key) && !agent.unlinked.contains(&key) {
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
                            agent.actions.push(Note { ts, text: agent.action.clone() });
                            if agent.actions.len() > MAX_ACTIONS {
                                agent.actions.remove(0);
                            }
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
                    said: None,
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
                    said: None,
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
                                said: None,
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
                    agent.last_message = clip(message, MAX_MESSAGE_CHARS);
                    agent.turn_ended = Some(ts);
                    // A turn that ends on a question is the agent waiting on
                    // you, even though Claude Code calls it finished.
                    if looks_like_question(message) {
                        let ask = Ask {
                            kind: WaitKind::Question,
                            text: last_paragraph(message),
                            raw: None,
                            said: None,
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
            // The agent's own words, as they are shown in its session.
            "MessageDisplay" if !from_subagent => {
                let text = first_paragraph(event.str("delta").unwrap_or(""));
                if event.get("final").and_then(Value::as_bool).unwrap_or(true) && !text.is_empty() {
                    if let Some(agent) = self.agent_mut(&session_id) {
                        agent.notes.push(Note { ts, text: clip(&text, 180) });
                        if agent.notes.len() > MAX_NOTES {
                            agent.notes.remove(0);
                        }
                    }
                }
            }
            // A session that ended and starts again is the same agent back.
            // One that has never worked still gets no desk from this.
            "SessionStart" => self.come_back(&session_id, ts),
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
