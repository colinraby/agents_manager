# Ground Control

A Mac menu bar app for watching and steering many Claude Code agents at once.

Running several agents in parallel on a laptop makes it hard to know which one is working, which is blocked on you, and which has finished. Ground Control shows them as a small office: working agents at their desks, agents that need you lined up at your door, and finished ones asleep until you close them out.

## Status

Early. The engine and a terminal view work against live sessions. There is no window yet.

| Stage | What | State |
| --- | --- | --- |
| 0 | Listen: capture what Claude Code really reports | In progress |
| 1 | The engine: hook events in, a list of agents out | First cut done |
| 2 | Menu bar and popout | Next |
| 3 | The office (full window) | |
| 4 | Launch and the calendar of recurring tasks | |
| 5 | Answer from the app | |
| 6 | Recurring tasks that start themselves | |
| 7 | Jira status and people | |

## Try the terminal view

Requires Rust, and the capture hook from `spikes/stage0` installed.

```sh
cargo test
cargo run -p gc-cli
```

It prints something like this (sample data):

```
GROUND CONTROL  10:15    1 waiting on feedback · 2 working · 1 not working · 21 in the back room

YOUR DOOR
   1 Otto   Fix onboarding flicker                    QUESTION · 11 min
        Two fixes work. Do you want the quick patch today, or the proper refactor?
        a) Quick patch  6 lines. Ships today.
        b) Proper refactor  About 140 lines. Removes the cause.

DESKS
   1 Otto   Fix onboarding flicker                    web              at your door
   2 Silas  Compare PDF export libraries              docs             working 9 min  fetch pptr.dev
   4 Juno   Billing webhook tests                     api              working 26 min  write dispute.test.ts
   6 Wren   Review PR #214                            mobile           not working, done 10:12  The review is posted.
```

## How it works

Claude Code reports events through [hooks](https://code.claude.com/docs/en/hooks.md): a prompt was sent, a tool is about to run, permission is needed, the turn ended. A small report-only hook appends each event to a local log. The engine in `crates/gc-core` replays that log into a list of agents with desks and states. Claude Code's own `claude agents --json` confirms which sessions are still alive.

Everything stays on your Mac. Captures hold prompts, commands and file contents, so they are never committed here.

## Where things are

- `crates/gc-core`: the engine and its tests
- `crates/gc-cli`: `gc`, the office in a terminal
- `spikes/stage0`: the capture hook
- `docs/DECISIONS.md`: what has been decided
- `docs/findings/stage-0.md`: what Claude Code reports, as observed
- `ground-control-handoff`: the original design handoff
