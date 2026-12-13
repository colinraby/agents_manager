//! Wording written by a small model: short titles, result lines, and how an
//! agent would phrase what it needs.
//!
//! State never waits on this. The engine decides desks and states from hook
//! events at once; wording arrives a few seconds later as an app record and
//! only improves what a card says. A call that fails is simply skipped.
//!
//! The calls go through the Claude Code login already on the machine
//! (`claude -p`), with tools off, no saved session, and no user settings
//! loaded, so they run no hooks and never appear as agents.

use crate::claude_command;
use gc_core::{Office, State, TitleSource, WaitKind};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Read;
use std::process::Stdio;
use std::time::{Duration, Instant};

const MODEL: &str = "haiku";
const TIMEOUT: Duration = Duration::from_secs(60);

const TURN_PROMPT: &str = r#"You write the short labels on a status board that one person uses to keep track of several AI coding agents working for them. Each agent is a card on the board. The person glances at a card for a second or two, so every label must be short, concrete, and supported by the material you are given. Do not add anything that is not in it.

The user message is JSON about one agent's turn that has just ended: `project` is the folder it works in, `current_title` is the label on its card now, `requests` are the latest things the person asked it (oldest first, possibly empty), `final_message` is what the agent said when the turn ended, and `notes` are things it said along the way.

Reply with these fields:

- `title`: the overall work in 3 to 6 words. This is the label the person uses to recognise this agent when switching between several ("oh yes, that is the one doing X"), so it names the thing being built, fixed or produced and what is being done to it, for example "Checkout page UX improvement", "Invoice PDF export with logo" or "Billing webhook tests". It covers the whole piece of work across `requests`, not this turn's step, so do not use words like "plan", "session", "discussion", "update" or "follow-up", and do not use the folder name alone. Use the person's own nouns. No final period. If `current_title` still describes the work, return it unchanged; change it only when it is wrong, names a single step, or is just the folder name.
- `result`: one sentence of at most 20 words, in the agent's first person ("I ..."), saying where the work stands: what got done, or what is in the way. Prefer specifics from the material, such as file names, counts and pull request numbers.
- `needs_reply`: true only when the agent stopped because it needs an answer or a decision from the person before it can go on. An offer of optional follow-up ("let me know if you want more"), a rhetorical question, or a question the agent answered itself is false.
- `question`: when `needs_reply` is true, what the agent needs to know, as one first-person sentence it would say at the person's desk. Otherwise an empty string."#;

const TITLE_PROMPT: &str = r#"You name agents' work on a status board that one person uses to keep track of several AI coding agents working for them. The title is how the person recognises an agent at a glance when switching between them ("oh yes, that is the one doing X"), so it names the overall piece of work, not the latest step.

The user message is JSON: `project` is the folder the agent works in, `requests` are things the person has asked this agent (oldest first), and `notes` are things the agent has said about its work.

Reply with `title`: the overall work in 3 to 6 words. Name the thing being built, fixed or produced and what is being done to it, for example "Checkout page UX improvement", "Invoice PDF export with logo" or "Billing webhook tests". Use the person's own nouns and keep a ticket or pull request number when it defines the work. Do not name a step or a moment in the work, so no "plan", "session", "discussion", "update" or "follow-up". Do not use the folder name alone. Leave off the final period."#;

const PERMISSION_PROMPT: &str = r#"You write one line for a status board that a person uses to keep track of AI coding agents working for them. An agent has stopped because it needs the person's permission to do something. The person sees the exact command or file directly below your line, so your job is to say plainly what is being asked, not to repeat the command.

The user message is JSON: `tool` is the kind of action, `request` is the exact command or file, `description` is the agent's own short description if it gave one, and `task` is what the agent is working on.

Reply with `said`: one question of at most 18 words, in the agent's first person, starting with "Can I", that says in plain words what the action would do. Name what would be changed, deleted, sent or run. If the request would delete data, push or publish something, or touch anything outside the project, say that plainly. Do not judge whether it is safe and do not add reassurance."#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Title,
    Turn,
    Permission,
}

#[derive(Debug, Clone)]
pub struct Job {
    /// Identifies this piece of wording, so it is asked for once.
    pub key: String,
    pub session_id: String,
    pub kind: Kind,
    pub turn: Option<f64>,
    pub input: Value,
}

/// What wording the office is missing. Pure, so it can be tested without a model.
pub fn plan(office: &Office, done: &HashSet<String>) -> Vec<Job> {
    let mut jobs = Vec::new();
    for agent in office.desks.values() {
        let session_id = agent.session_id.clone();
        match &agent.state {
            State::Working => {
                let has_material = !agent.requests.is_empty() || !agent.notes.is_empty();
                if agent.title_source <= TitleSource::Prompt && has_material {
                    jobs.push(title_job(agent));
                }
            }
            State::Waiting { ask } if ask.kind == WaitKind::Permission => {
                if let (None, Some(raw)) = (&ask.said, &ask.raw) {
                    jobs.push(Job {
                        key: format!("perm:{session_id}:{:.3}", agent.since),
                        session_id,
                        kind: Kind::Permission,
                        turn: None,
                        input: json!({
                            "tool": ask.tool,
                            "request": raw,
                            "description": ask.text,
                            "task": agent.title,
                        }),
                    });
                }
            }
            state => {
                let finished = matches!(state, State::NotWorking { stopped_early: false, .. });
                let asked_in_text = matches!(state, State::Waiting { ask } if ask.plain_text);
                let described = agent.worded_turn.is_some() && agent.worded_turn == agent.turn_ended;
                if let (true, Some(turn), false) = (
                    (finished || asked_in_text) && !described,
                    agent.turn_ended,
                    agent.last_message.is_empty(),
                ) {
                    let notes: Vec<&str> = agent.notes.iter().rev().take(8).rev().map(|n| n.text.as_str()).collect();
                    jobs.push(Job {
                        key: format!("turn:{session_id}:{turn:.3}"),
                        session_id,
                        kind: Kind::Turn,
                        turn: Some(turn),
                        input: json!({
                            "project": agent.project,
                            "current_title": agent.title,
                            "requests": agent.requests,
                            "final_message": agent.last_message,
                            "notes": notes,
                        }),
                    });
                }
            }
        }
    }
    jobs.retain(|job| !done.contains(&job.key));
    jobs
}

/// A request for a title that names the agent's overall work.
pub fn title_job(agent: &gc_core::Agent) -> Job {
    let notes: Vec<&str> = agent.notes.iter().rev().take(8).rev().map(|n| n.text.as_str()).collect();
    let mut requests = agent.requests.clone();
    if requests.is_empty() && !agent.first_prompt.is_empty() {
        requests.push(agent.first_prompt.clone());
    }
    Job {
        key: format!("title:{}", agent.session_id),
        session_id: agent.session_id.clone(),
        kind: Kind::Title,
        turn: None,
        input: json!({ "project": agent.project, "requests": requests, "notes": notes }),
    }
}

fn schema(kind: Kind) -> Value {
    let text = json!({ "type": "string" });
    let (properties, required) = match kind {
        Kind::Title => (json!({ "title": text }), json!(["title"])),
        Kind::Permission => (json!({ "said": text }), json!(["said"])),
        Kind::Turn => (
            json!({ "title": text, "result": text, "needs_reply": { "type": "boolean" }, "question": text }),
            json!(["title", "result", "needs_reply", "question"]),
        ),
    };
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

/// Asks the model and returns the app record to append, or `None` if the
/// call failed. Takes a few seconds; call it off the main thread.
pub fn run(job: &Job) -> Option<Value> {
    let prompt = match job.kind {
        Kind::Title => TITLE_PROMPT,
        Kind::Turn => TURN_PROMPT,
        Kind::Permission => PERMISSION_PROMPT,
    };
    let mut child = claude_command()
        .args(["-p", "--model", MODEL, "--tools", "", "--no-session-persistence", "--setting-sources="])
        .args(["--system-prompt", prompt, "--output-format", "json"])
        .args(["--json-schema", &schema(job.kind).to_string()])
        .arg(job.input.to_string())
        .current_dir(std::env::temp_dir())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return None,
        }
    }
    let mut output = String::new();
    child.stdout.take()?.read_to_string(&mut output).ok()?;
    let reply: Value = serde_json::from_str(output.trim()).ok()?;
    if reply.get("is_error").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let fields = reply.get("structured_output")?.as_object()?;

    let mut action = json!({ "kind": "wording", "session_id": job.session_id });
    if let Some(turn) = job.turn {
        action["turn"] = json!(turn);
    }
    for key in ["title", "result", "needs_reply", "question", "said"] {
        if let Some(value) = fields.get(key) {
            action[key] = value.clone();
        }
    }
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gc_core::Record;

    fn office(lines: &[Value]) -> Office {
        let records: Vec<Record> = lines.iter().filter_map(|l| Record::parse(&l.to_string())).collect();
        Office::from_records(&records)
    }

    fn hook(ts: f64, name: &str, extra: Value) -> Value {
        let mut event = json!({ "session_id": "s1", "hook_event_name": name, "cwd": "/code/web" });
        for (key, value) in extra.as_object().unwrap() {
            event[key] = value.clone();
        }
        json!({ "ts": ts, "env": {}, "event": event })
    }

    #[test]
    fn a_working_agent_with_a_rough_title_gets_a_title_job_once() {
        let o = office(&[hook(1.0, "UserPromptSubmit", json!({ "prompt": "the flicker is back, track it down" }))]);
        let jobs = plan(&o, &HashSet::new());
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].kind, Kind::Title);
        let done: HashSet<String> = [jobs[0].key.clone()].into();
        assert!(plan(&o, &done).is_empty());
    }

    #[test]
    fn a_finished_turn_gets_a_turn_job_tied_to_that_turn() {
        let o = office(&[
            hook(1.0, "UserPromptSubmit", json!({ "prompt": "Review PR #214" })),
            hook(90.0, "Stop", json!({ "last_assistant_message": "The review is posted." })),
        ]);
        let jobs = plan(&o, &HashSet::new());
        assert_eq!(jobs.len(), 1);
        assert_eq!((jobs[0].kind, jobs[0].turn), (Kind::Turn, Some(90.0)));
        assert_eq!(jobs[0].input["final_message"], "The review is posted.");
    }

    #[test]
    fn a_permission_request_gets_a_phrasing_job_with_the_exact_request() {
        let o = office(&[
            hook(1.0, "UserPromptSubmit", json!({ "prompt": "Retire legacy sessions table" })),
            hook(10.0, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "npm run migrate" } })),
        ]);
        let jobs = plan(&o, &HashSet::new());
        assert_eq!(jobs.len(), 1);
        assert_eq!(jobs[0].kind, Kind::Permission);
        assert_eq!(jobs[0].input["request"], "Bash: npm run migrate");
    }

    #[test]
    fn schemas_name_every_required_field() {
        for kind in [Kind::Title, Kind::Turn, Kind::Permission] {
            let s = schema(kind);
            for field in s["required"].as_array().unwrap() {
                assert!(s["properties"].get(field.as_str().unwrap()).is_some());
            }
        }
    }
}
