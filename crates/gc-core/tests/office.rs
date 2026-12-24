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
fn closing_the_session_frees_the_desk_and_a_returning_session_is_the_same_agent() {
    let mut records = vec![
        prompt(1.0, "s1", "Fix APP-231 export"),
        prompt(2.0, "s2", "Second task"),
        hook(100.0, "s1", "SessionEnd", json!({ "reason": "other" })),
    ];
    let o = office(&records);
    assert!(!o.desks.contains_key(&1), "the desk is free again");
    assert_eq!(o.closed.len(), 1);
    assert_eq!(o.closed[0].reason, "session closed (other)");

    records.push(prompt(200.0, "s1", "One more thing"));
    let o = office(&records);
    let back = o.agent("s1").expect("s1 is seated again");
    assert_eq!((back.desk, back.name.as_str(), back.robot.as_str()), (1, "Otto", "otto"));
    assert_eq!(back.title, "Fix APP-231 export");
    assert_eq!(back.tickets, vec!["APP-231"]);
    assert!(o.closed.is_empty());
}

#[test]
fn a_returning_agent_gets_a_free_name_when_its_own_was_taken() {
    let mut records = vec![
        prompt(1.0, "s1", "Fix APP-231 export"),
        prompt(2.0, "s2", "Second task"),
        hook(100.0, "s1", "SessionEnd", json!({ "reason": "other" })),
        prompt(150.0, "s3", "Third task"),
    ];
    let o = office(&records);
    assert_eq!(o.desks[&1].session_id, "s3", "a new agent takes the lowest open desk");
    assert_eq!(o.desks[&1].name, "Otto", "and the first name nobody is using");

    // It comes back because it works again.
    records.push(prompt(200.0, "s1", "One more thing"));
    let o = office(&records);
    let back = o.agent("s1").expect("s1 is seated again");
    assert_eq!(back.desk, 3);
    assert_eq!((back.name.as_str(), back.robot.as_str()), ("Juno", "juno"), "Otto and Ada are taken");
    assert_eq!(back.title, "Fix APP-231 export", "it is still the same piece of work");
    assert_eq!(back.tickets, vec!["APP-231"]);

    // It comes back because its session started again.
    records.pop();
    records.push(hook(200.0, "s1", "SessionStart", json!({ "source": "resume" })));
    let o = office(&records);
    assert_eq!(o.agent("s1").expect("s1 is back").name, "Juno");

    let mut names: Vec<&str> = o.desks.values().map(|a| a.name.as_str()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), o.desks.len(), "no two agents on the floor share a name");
}

#[test]
fn a_session_that_restarts_comes_back_to_a_desk_as_it_was() {
    // The app a session runs in restarts: every session ends, then starts
    // again under the same id a few seconds later.
    let mut records = vec![
        prompt(1.0, "s1", "Fix APP-231 export"),
        prompt(2.0, "s2", "Second task"),
        hook(50.0, "s1", "Stop", json!({ "last_assistant_message": "I fixed the export and opened a pull request." })),
        app(60.0, json!({ "kind": "reviewed", "session_id": "s1" })),
        hook(70.0, "s2", "Stop", json!({ "last_assistant_message": "The second task is done." })),
        prompt(80.0, "s3", "Third task"),
        hook(100.0, "s1", "SessionEnd", json!({ "reason": "other" })),
        hook(100.0, "s2", "SessionEnd", json!({ "reason": "other" })),
        hook(100.0, "s3", "SessionEnd", json!({ "reason": "other" })),
    ];
    assert!(office(&records).desks.is_empty(), "until they start again, they have left");

    for session in ["s1", "s2", "s3"] {
        records.push(hook(110.0, session, "SessionStart", json!({ "source": "resume" })));
    }
    let o = office(&records);
    assert!(o.closed.is_empty());

    let dormant = o.agent("s1").expect("s1 is back");
    assert_eq!((dormant.name.as_str(), dormant.title.as_str()), ("Otto", "Fix APP-231 export"));
    assert_eq!(dormant.tickets, vec!["APP-231"]);
    assert_eq!(dormant.reviewed, Some(60.0), "a result the person reviewed stays reviewed");
    assert_eq!(dormant.since, 50.0, "and it has been done since it finished, not since the restart");

    let unreviewed = o.agent("s2").expect("s2 is back");
    assert!(unreviewed.needs_review(), "a result nobody has looked at still waits for review");

    let cut_off = o.agent("s3").expect("s3 is back");
    assert!(
        matches!(&cut_off.state, State::NotWorking { stopped_early: true, .. }),
        "a turn that was running did not survive the restart"
    );
    assert_eq!(cut_off.since, 110.0);
    assert!(cut_off.needs_review());
}

#[test]
fn a_question_the_turn_ended_on_survives_a_restart() {
    let o = office(&[
        prompt(1.0, "s1", "Plan the migration"),
        hook(50.0, "s1", "Stop", json!({ "last_assistant_message": "I drafted the plan.\n\nShould I start with the users table?" })),
        hook(100.0, "s1", "SessionEnd", json!({ "reason": "other" })),
        hook(110.0, "s1", "SessionStart", json!({ "source": "resume" })),
    ]);
    let agent = o.agent("s1").expect("s1 is back");
    assert!(agent.is_waiting(), "it is still waiting on the answer");
    assert_eq!(agent.since, 50.0);
}

#[test]
fn an_agent_the_person_closed_out_does_not_come_back_on_a_restart() {
    let mut records = vec![
        prompt(1.0, "s1", "First task"),
        hook(50.0, "s1", "Stop", json!({ "last_assistant_message": "Done." })),
        app(60.0, json!({ "kind": "close_out", "session_id": "s1" })),
        hook(100.0, "s1", "SessionEnd", json!({ "reason": "other" })),
        hook(110.0, "s1", "SessionStart", json!({ "source": "resume" })),
    ];
    let o = office(&records);
    assert!(o.desks.is_empty(), "closing out is the person's decision, and a restart does not undo it");
    assert_eq!(o.closed[0].reason, "closed out by you");

    records.push(prompt(200.0, "s1", "One more thing"));
    assert_eq!(office(&records).agent("s1").expect("it works again, so it is seated").name, "Otto");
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

#[test]
fn the_agents_own_words_are_kept_as_notes() {
    let o = office(&[
        prompt(1.0, "s1", "Fix onboarding flicker"),
        hook(40.0, "s1", "MessageDisplay", json!({ "delta": "I reproduced it. The profile loader renders twice on mount.\n\nNext I will try two fixes.", "final": true })),
        hook(41.0, "s1", "MessageDisplay", json!({ "delta": "from a subagent", "final": true, "agent_id": "a1" })),
    ]);
    let notes = &o.desks[&1].notes;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].text, "I reproduced it. The profile loader renders twice on mount.");
}

#[test]
fn model_wording_improves_a_title_but_never_overrides_the_person() {
    let wording = |ts, title: &str| app(ts, json!({ "kind": "wording", "session_id": "s1", "title": title }));
    let mut records = vec![
        prompt(1.0, "s1", "the flicker on the onboarding screen is back, can you track it down"),
        wording(5.0, "Fix onboarding flicker"),
    ];
    assert_eq!(office(&records).desks[&1].title, "Fix onboarding flicker");

    records.push(app(6.0, json!({ "kind": "rename", "session_id": "s1", "title": "Flicker (urgent)" })));
    records.push(wording(7.0, "Something else"));
    assert_eq!(office(&records).desks[&1].title, "Flicker (urgent)");
}

#[test]
fn model_wording_can_correct_the_quick_guess_about_a_question() {
    let stop = |ts, text: &str| hook(ts, "s1", "Stop", json!({ "last_assistant_message": text }));
    // The quick check sees no question mark, but the agent is waiting on a decision.
    let waiting = office(&[
        prompt(1.0, "s1", "Compare PDF libraries"),
        stop(90.0, "Both options work. Tell me which one you want and I will ship it."),
        app(94.0, json!({ "kind": "wording", "session_id": "s1", "turn": 90.0, "result": "I compared both options.",
            "needs_reply": true, "question": "Which option should I ship?" })),
    ]);
    match &waiting.desks[&1].state {
        State::Waiting { ask } => assert_eq!(ask.text, "Which option should I ship?"),
        other => panic!("expected waiting, got {other:?}"),
    }
    assert_eq!(waiting.desks[&1].since, 90.0, "the wait is counted from when the turn ended");

    // The quick check sees a question mark, but it was only an offer.
    let done = office(&[
        prompt(1.0, "s1", "Review PR #214"),
        stop(90.0, "The review is posted.\n\nWant me to look at anything else?"),
        app(94.0, json!({ "kind": "wording", "session_id": "s1", "turn": 90.0, "result": "I posted the review on PR #214.",
            "needs_reply": false, "question": "" })),
    ]);
    assert_eq!(
        done.desks[&1].state,
        State::NotWorking { summary: "I posted the review on PR #214.".to_string(), stopped_early: false }
    );
}

#[test]
fn wording_for_an_old_turn_is_dropped() {
    let o = office(&[
        prompt(1.0, "s1", "Review PR #214"),
        hook(90.0, "s1", "Stop", json!({ "last_assistant_message": "Done." })),
        prompt(100.0, "s1", "Now fix the two blocking issues"),
        app(101.0, json!({ "kind": "wording", "session_id": "s1", "turn": 90.0, "result": "I posted the review.", "needs_reply": false })),
    ]);
    assert_eq!(o.desks[&1].state, State::Working, "late wording must not put a working agent to sleep");
}

#[test]
fn a_permission_request_can_carry_the_agents_own_phrasing_beside_the_exact_command() {
    let o = office(&[
        prompt(1.0, "s1", "Retire legacy sessions table"),
        hook(10.0, "s1", "PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "npm run migrate -- 0042" } })),
        app(13.0, json!({ "kind": "wording", "session_id": "s1", "said": "Can I run migration 0042?" })),
    ]);
    match &o.desks[&1].state {
        State::Waiting { ask } => {
            assert_eq!(ask.said.as_deref(), Some("Can I run migration 0042?"));
            assert_eq!(ask.raw.as_deref(), Some("Bash: npm run migrate -- 0042"));
        }
        other => panic!("expected waiting, got {other:?}"),
    }
}

#[test]
fn an_agent_with_several_tickets_is_done_only_when_every_ticket_is_done() {
    let ticket = |ts, key: &str, category: &str| app(ts, json!({ "kind": "ticket", "key": key, "summary": "x", "status": category, "category": category }));
    let mut records = vec![
        prompt(1.0, "s1", "Finish DEV-12 and DEV-15"),
        ticket(5.0, "DEV-12", "done"),
        ticket(5.0, "DEV-15", "indeterminate"),
    ];
    let o = office(&records);
    assert_eq!(o.desks[&1].tickets, vec!["DEV-12", "DEV-15"]);
    assert!(!o.tickets_done(&o.desks[&1]), "one ticket closing changes nothing on its own");

    records.push(ticket(60.0, "DEV-15", "done"));
    let o = office(&records);
    assert!(o.tickets_done(&o.desks[&1]));
    assert!(o.desks.contains_key(&1), "Jira never closes an agent");
}

#[test]
fn only_keys_from_real_jira_projects_count_as_tickets() {
    let o = office(&[
        prompt(1.0, "s1", "Fix DEV-12, and bump the ABC-9 fixture"),
        app(2.0, json!({ "kind": "projects", "keys": ["DEV", "WEB"] })),
        prompt(3.0, "s1", "Also see WEB-4 and XYZ-1"),
    ]);
    assert_eq!(o.desks[&1].tickets, vec!["DEV-12", "WEB-4"]);
}

#[test]
fn a_ticket_the_person_unlinked_is_not_linked_again_automatically() {
    let auto = |ts| app(ts, json!({ "kind": "link_ticket", "session_id": "s1", "key": "DEV-12", "auto": true }));
    let mut records = vec![prompt(1.0, "s1", "Work on the export"), auto(2.0)];
    assert_eq!(office(&records).desks[&1].tickets, vec!["DEV-12"]);

    records.push(app(3.0, json!({ "kind": "unlink_ticket", "session_id": "s1", "key": "DEV-12" })));
    records.push(auto(4.0));
    assert!(office(&records).desks[&1].tickets.is_empty());

    records.push(app(5.0, json!({ "kind": "link_ticket", "session_id": "s1", "key": "DEV-12" })));
    assert_eq!(office(&records).desks[&1].tickets, vec!["DEV-12"], "linking by hand always works");
}

#[test]
fn the_model_can_refine_its_own_title_as_the_work_becomes_clear() {
    let wording = |ts, title: &str| app(ts, json!({ "kind": "wording", "session_id": "s1", "title": title }));
    let o = office(&[
        prompt(1.0, "s1", "can you look at exporting invoices as PDF"),
        wording(5.0, "Invoice PDF export plan"),
        prompt(50.0, "s1", "put the company logo on each page"),
        wording(90.0, "Invoice PDF export with logo"),
    ]);
    assert_eq!(o.desks[&1].title, "Invoice PDF export with logo");
    assert_eq!(o.desks[&1].requests.len(), 2, "the person's requests are kept so a title can cover the whole job");
}

#[test]
fn recent_actions_are_kept_for_the_briefing() {
    let o = office(&[
        prompt(1.0, "s1", "Billing webhook tests"),
        pre(2.0, "s1", "Read", "t1", json!({ "file_path": "/repo/stripe.ts" })),
        pre(3.0, "s1", "Write", "t2", json!({ "file_path": "/repo/dispute.test.ts" })),
    ]);
    let actions: Vec<&str> = o.desks[&1].actions.iter().map(|a| a.text.as_str()).collect();
    assert_eq!(actions, vec!["read stripe.ts", "write dispute.test.ts"]);
}

#[test]
fn agents_in_one_repository_share_a_project_and_the_person_can_name_it() {
    let mut records = vec![
        prompt(1.0, "s1", "Fix onboarding flicker"),
        prompt(2.0, "s2", "Add CSV export to reports"),
        // Two folders of one repository: its top folder and a worktree.
        app(3.0, json!({ "kind": "repo", "cwd": "/Users/sam/code/web", "root": "/Users/sam/code/web", "name": "web app", "color": 0 })),
        app(4.0, json!({ "kind": "repo", "cwd": "/Users/sam/code/web-fix", "root": "/Users/sam/code/web", "name": "ignored", "color": 3 })),
        app(5.0, json!({ "kind": "repo", "cwd": "/Users/sam/code/api", "root": "/Users/sam/code/api", "name": "api", "color": 1 })),
    ];
    let o = office(&records);
    assert_eq!(o.repos.len(), 2, "a second folder of a known repository adds no project");
    let shared = o.repo_of(&o.desks[&1].cwd).expect("the first agent's project");
    assert_eq!(o.repo_of(&o.desks[&2].cwd), Some(shared), "both agents work in the same project");
    assert_eq!((shared.name.as_str(), shared.color, shared.named), ("web app", 0, false));
    assert_eq!(o.repo_of("/Users/sam/code/web-fix").map(|r| r.root.as_str()), Some("/Users/sam/code/web"));
    assert!(o.repo_of("/Users/sam/code/unknown").is_none());

    records.push(app(6.0, json!({ "kind": "name_repo", "root": "/Users/sam/code/web", "name": "  Storefront  " })));
    records.push(app(7.0, json!({ "kind": "name_repo", "root": "/Users/sam/code/web", "name": "   " })));
    let o = office(&records);
    let repo = &o.repos[0];
    assert_eq!((repo.name.as_str(), repo.color, repo.named), ("Storefront", 0, true), "an empty name changes nothing");
    assert_eq!(o.repos[1].name, "api", "projects keep the order they first appeared in");
}

#[test]
fn a_colour_the_person_picks_is_kept_and_the_project_wearing_it_swaps() {
    let repo = |ts: f64, name: &str, color: u32| {
        let root = format!("/Users/sam/code/{name}");
        app(ts, json!({ "kind": "repo", "cwd": root, "root": root, "name": name, "color": color }))
    };
    let pick = |ts: f64, name: &str, color: u32| {
        app(ts, json!({ "kind": "color_repo", "root": format!("/Users/sam/code/{name}"), "color": color }))
    };
    let mut records = vec![repo(1.0, "web", 0), repo(2.0, "api", 1), repo(3.0, "docs", 2), pick(4.0, "api", 0)];
    let o = office(&records);
    let colours: Vec<(u32, bool)> = o.repos.iter().map(|r| (r.color, r.color_chosen)).collect();
    assert_eq!(colours, vec![(1, false), (0, true), (2, false)], "web and api trade colours");

    // Asking for a colour another project was given by hand does not take it away.
    records.push(pick(5.0, "docs", 0));
    records.push(pick(6.0, "unknown", 4));
    let o = office(&records);
    let colours: Vec<(u32, bool)> = o.repos.iter().map(|r| (r.color, r.color_chosen)).collect();
    assert_eq!(colours, vec![(1, false), (0, true), (0, true)]);
}

fn stop(ts: f64, session: &str, message: &str) -> Record {
    hook(ts, session, "Stop", json!({ "last_assistant_message": message }))
}

#[test]
fn finished_work_waits_for_review_until_the_person_marks_it() {
    let mut records = vec![
        prompt(1.0, "s1", "Design the invoice export"),
        stop(5.0, "s1", "The design is written up in docs/export.md."),
        prompt(2.0, "s2", "Billing webhook tests"),
        stop(4.0, "s2", "All 22 tests pass."),
        prompt(3.0, "s3", "Compare PDF libraries"),
    ];
    let o = office(&records);
    assert!(o.desks[&1].needs_review() && o.desks[&2].needs_review() && !o.desks[&3].needs_review());
    assert_eq!((o.counts().not_working, o.counts().to_review), (2, 2));
    let pile: Vec<u32> = o.to_review().iter().map(|a| a.desk).collect();
    assert_eq!(pile, vec![2, 1], "the oldest result is first in the pile");

    // Reviewed: the agent keeps its desk and goes dormant.
    records.push(app(10.0, json!({ "kind": "reviewed", "session_id": "s1" })));
    records.push(app(10.5, json!({ "kind": "reviewed", "session_id": "s3" })));
    let o = office(&records);
    assert_eq!(o.desks[&1].reviewed, Some(10.0));
    assert_eq!(o.desks[&1].since, 5.0, "reviewing does not change when the work finished");
    assert_eq!(o.desks[&3].reviewed, None, "a working agent has nothing to review");
    assert_eq!((o.counts().not_working, o.counts().to_review), (2, 1));

    // It can go back in the pile.
    let mut back = records.clone();
    back.push(app(11.0, json!({ "kind": "unreviewed", "session_id": "s1" })));
    assert!(office(&back).desks[&1].needs_review());

    // More work produces a new result, which starts unreviewed.
    records.push(prompt(20.0, "s1", "Now add the totals row"));
    let o = office(&records);
    assert_eq!((o.desks[&1].state.clone(), o.desks[&1].reviewed), (State::Working, None));
    records.push(stop(30.0, "s1", "The totals row is in."));
    let o = office(&records);
    assert!(o.desks[&1].needs_review());
    assert_eq!(o.desks[&1].since, 30.0);
}
