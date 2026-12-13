//! The state model, tested with made-up events in the shape Claude Code
//! sends. No real captures live in this repo.

use gc_core::{Office, Record, State, WaitKind};
use serde_json::{json, Value};

const VSCODE: &str = "claude-vscode";

fn hook(ts: f64, session: &str, name: &str, extra: Value) -> Record {
    let mut event = json!({ "session_id": session, "hook_event_name": name, "cwd": "/Users/sam/code/web" });
    for (key, value) in extra.as_object().unwrap() {
        event[key] = value.clone();
    }
    let line = json!({ "ts": ts, "env": { "CLAUDE_CODE_ENTRYPOINT": VSCODE }, "event": event }).to_string();
    Record::parse(&line).expect("a hook record")
}

fn app(ts: f64, action: Value) -> Record {
    Record::parse(&json!({ "ts": ts, "app": action }).to_string()).expect("an app record")
}

fn prompt(ts: f64, session: &str, text: &str) -> Record {
    hook(ts, session, "UserPromptSubmit", json!({ "prompt": text }))
}

fn pre(ts: f64, session: &str, tool: &str, id: &str, input: Value) -> Record {
    hook(ts, session, "PreToolUse", json!({ "tool_name": tool, "tool_use_id": id, "tool_input": input }))
}

fn post(ts: f64, session: &str, tool: &str, id: &str) -> Record {
    hook(ts, session, "PostToolUse", json!({ "tool_name": tool, "tool_use_id": id }))
}

fn office(records: &[Record]) -> Office {
    Office::from_records(records)
}

#[test]
fn a_session_gets_a_desk_only_when_it_works() {
    let idle = [hook(1.0, "s1", "SessionStart", json!({ "source": "startup" }))];
    assert!(office(&idle).desks.is_empty(), "an open but idle session stays in the back room");

    let o = office(&[prompt(2.0, "s1", "Fix onboarding flicker")]);
    let agent = &o.desks[&1];
    assert_eq!((agent.name.as_str(), agent.robot.as_str()), ("Otto", "otto"));
    assert_eq!(agent.title, "Fix onboarding flicker");
    assert_eq!(agent.surface, "VS Code");
    assert_eq!(agent.state, State::Working);
}

#[test]
fn tool_calls_update_the_action_line() {
    let o = office(&[
        prompt(1.0, "s1", "Billing webhook tests"),
        pre(2.0, "s1", "Write", "t1", json!({ "file_path": "/repo/tests/hooks/dispute.test.ts" })),
    ]);
    assert_eq!(o.desks[&1].action, "write dispute.test.ts");
    assert_eq!(o.desks[&1].files, vec!["dispute.test.ts"]);
}

#[test]
fn a_permission_request_sends_the_agent_to_the_door_and_allowing_brings_it_back() {
    let command = json!({ "command": "npm run migrate -- 0042", "description": "Run migration 0042 on staging" });
    let mut records = vec![
        prompt(1.0, "s1", "Retire legacy sessions table"),
        pre(10.0, "s1", "Bash", "t1", command.clone()),
        hook(10.1, "s1", "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": command })),
    ];
    let o = office(&records);
    match &o.desks[&1].state {
        State::Waiting { ask } => {
            assert_eq!(ask.kind, WaitKind::Permission);
            assert_eq!(ask.text, "run migration 0042 on staging");
            assert_eq!(ask.raw.as_deref(), Some("Bash: npm run migrate -- 0042"), "the exact command is always kept");
        }
        other => panic!("expected waiting, got {other:?}"),
    }
    assert_eq!(o.desks[&1].since, 10.1);
    assert_eq!(o.door().len(), 1);

    records.push(post(250.0, "s1", "Bash", "t1"));
    let o = office(&records);
    assert_eq!(o.desks[&1].state, State::Working);
    assert_eq!(o.desks[&1].since, 250.0);
}

#[test]
fn a_denied_permission_ends_the_wait_at_the_next_tool_call() {
    let o = office(&[
        prompt(1.0, "s1", "Retire legacy sessions table"),
        pre(10.0, "s1", "Bash", "t1", json!({ "command": "rm -rf build" })),
        hook(10.1, "s1", "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "rm -rf build" } })),
        pre(60.0, "s1", "Read", "t2", json!({ "file_path": "/repo/README.md" })),
    ]);
    assert_eq!(o.desks[&1].state, State::Working);
    assert_eq!(o.desks[&1].action, "read README.md");
}

#[test]
fn parallel_tool_calls_do_not_cancel_a_wait() {
    let o = office(&[
        prompt(1.0, "s1", "Tidy the repo"),
        pre(10.00, "s1", "Bash", "t1", json!({ "command": "rm -rf build" })),
        hook(10.05, "s1", "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "rm -rf build" } })),
        pre(10.10, "s1", "Read", "t2", json!({ "file_path": "/repo/a.txt" })),
        post(10.30, "s1", "Read", "t2"),
    ]);
    assert!(o.desks[&1].is_waiting(), "a sibling call in the same batch is not an answer");
}

#[test]
fn a_multiple_choice_question_keeps_its_choices() {
    let questions = json!({ "questions": [{
        "question": "Quick patch today, or the proper refactor?", "header": "Fix",
        "options": [
            { "label": "Quick patch", "description": "6 lines. Ships today." },
            { "label": "Proper refactor", "description": "About 140 lines." }
        ], "multiSelect": false
    }]});
    let mut records = vec![
        prompt(1.0, "s1", "Fix onboarding flicker"),
        pre(20.0, "s1", "AskUserQuestion", "q1", questions),
    ];
    let o = office(&records);
    match &o.desks[&1].state {
        State::Waiting { ask } => {
            assert_eq!(ask.kind, WaitKind::Question);
            assert_eq!(ask.text, "Quick patch today, or the proper refactor?");
            assert_eq!(ask.choices.len(), 2);
            assert_eq!(ask.choices[0].label, "Quick patch");
            assert!(!ask.plain_text);
        }
        other => panic!("expected waiting, got {other:?}"),
    }
    // Work by a subagent in the meantime is not an answer.
    records.push(hook(25.0, "s1", "PostToolUse", json!({ "tool_name": "Read", "tool_use_id": "x9", "agent_id": "a1" })));
    assert!(office(&records).desks[&1].is_waiting());

    records.push(post(40.0, "s1", "AskUserQuestion", "q1"));
    assert_eq!(office(&records).desks[&1].state, State::Working);
}

#[test]
fn a_turn_that_ends_on_a_question_is_waiting_not_finished() {
    let asked = office(&[
        prompt(1.0, "s1", "Compare PDF libraries"),
        hook(90.0, "s1", "Stop", json!({ "last_assistant_message": "I compared three.\n\nShould I go with Puppeteer?" })),
    ]);
    match &asked.desks[&1].state {
        State::Waiting { ask } => {
            assert!(ask.plain_text);
            assert_eq!(ask.text, "Should I go with Puppeteer?");
        }
        other => panic!("expected waiting, got {other:?}"),
    }

    let done = office(&[
        prompt(1.0, "s1", "Review PR #214"),
        hook(90.0, "s1", "Stop", json!({ "last_assistant_message": "The review is posted.\n\nTwo comments are blocking." })),
    ]);
    assert_eq!(
        done.desks[&1].state,
        State::NotWorking { summary: "The review is posted.".to_string(), stopped_early: false }
    );
    assert_eq!(done.counts().not_working, 1);
}

#[test]
fn a_turn_that_leaves_background_work_running_is_still_working() {
    let o = office(&[
        prompt(1.0, "s1", "Run the long build"),
        hook(30.0, "s1", "Stop", json!({ "last_assistant_message": "The build is running.", "background_tasks": [{ "id": "b1" }] })),
    ]);
    assert_eq!(o.desks[&1].state, State::Working);
    assert_eq!(o.desks[&1].action, "waiting on 1 background task");
}

#[test]
fn a_turn_claude_code_starts_itself_does_not_rename_the_task() {
    let o = office(&[
        prompt(1.0, "s1", "Ship the release"),
        hook(50.0, "s1", "Stop", json!({ "last_assistant_message": "Started." })),
        prompt(90.0, "s1", "<task-notification>\n<task-id>b1</task-id>\n</task-notification>"),
    ]);
    assert_eq!(o.desks[&1].title, "Ship the release");
    assert_eq!(o.desks[&1].state, State::Working, "the agent is awake again");
}

#[test]
fn subagents_never_get_desks() {
    let o = office(&[
        prompt(1.0, "s1", "Audit the API"),
        hook(2.0, "s1", "SubagentStart", json!({ "agent_id": "a1", "agent_type": "Explore" })),
        hook(3.0, "s1", "PreToolUse", json!({ "tool_name": "Grep", "tool_use_id": "g1", "agent_id": "a1", "tool_input": { "pattern": "TODO" } })),
        hook(4.0, "s1", "Stop", json!({ "agent_id": "a1", "last_assistant_message": "done?" })),
    ]);
    assert_eq!(o.desks.len(), 1);
    assert_eq!(o.desks[&1].state, State::Working, "a subagent finishing is not the agent finishing");
    assert_eq!(o.desks[&1].action, "thinking");
}

#[test]
fn the_line_at_the_door_is_longest_wait_first_and_desks_do_not_move() {
    let ask = |ts, s: &str| hook(ts, s, "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "ls" } }));
    let o = office(&[
        prompt(1.0, "s1", "One"),
        prompt(2.0, "s2", "Two"),
        prompt(3.0, "s3", "Three"),
        ask(50.0, "s3"),
        ask(60.0, "s1"),
    ]);
    let line: Vec<u32> = o.door().iter().map(|a| a.desk).collect();
    assert_eq!(line, vec![3, 1]);
    let names: Vec<&str> = o.desks.values().map(|a| a.name.as_str()).collect();
    assert_eq!(names, vec!["Otto", "Ada", "Juno"]);
    assert_eq!((o.counts().waiting, o.counts().working), (2, 1));
}

#[test]
fn closing_the_session_frees_the_desk_and_a_returning_session_keeps_its_identity() {
    let mut records = vec![
        prompt(1.0, "s1", "Fix APP-231 export"),
        prompt(2.0, "s2", "Second task"),
        hook(100.0, "s1", "SessionEnd", json!({ "reason": "other" })),
    ];
    let o = office(&records);
    assert!(!o.desks.contains_key(&1), "the desk is free again");
    assert_eq!(o.closed.len(), 1);
    assert_eq!(o.closed[0].reason, "session closed (other)");

    records.push(prompt(150.0, "s3", "Third task"));
    records.push(prompt(200.0, "s1", "One more thing"));
    let o = office(&records);
    assert_eq!(o.desks[&1].session_id, "s3", "a new agent takes the lowest open desk");
    let back = o.agent("s1").expect("s1 is seated again");
    assert_eq!(back.desk, 3);
    assert_eq!(back.name, "Otto");
    assert_eq!(back.title, "Fix APP-231 export");
    assert_eq!(back.tickets, vec!["APP-231"]);
    assert!(o.closed.is_empty());
}

#[test]
fn close_out_rename_and_tickets_are_the_persons_own_records() {
    let o = office(&[
        prompt(1.0, "s1", "Something vague"),
        prompt(2.0, "s2", "Other"),
        app(5.0, json!({ "kind": "rename", "session_id": "s1", "title": "Add CSV export to reports" })),
        app(6.0, json!({ "kind": "link_ticket", "session_id": "s1", "key": "APP-231" })),
        app(7.0, json!({ "kind": "link_ticket", "session_id": "s1", "key": "APP-240" })),
        app(8.0, json!({ "kind": "close_out", "session_id": "s2" })),
    ]);
    assert_eq!(o.desks[&1].title, "Add CSV export to reports");
    assert_eq!(o.desks[&1].tickets, vec!["APP-231", "APP-240"]);
    assert_eq!(o.desks.len(), 1);
    assert_eq!(o.closed[0].reason, "closed out by you");
}

#[test]
fn ground_controls_own_sessions_are_ignored() {
    let line = json!({
        "ts": 1.0,
        "env": { "GROUND_CONTROL_INTERNAL": "1" },
        "event": { "session_id": "s9", "hook_event_name": "UserPromptSubmit", "prompt": "Summarise this" }
    });
    let o = office(&[Record::parse(&line.to_string()).unwrap()]);
    assert!(o.desks.is_empty());
}
