# Agent Control

A Mac menu bar app for watching and steering many Claude Code agents at once.

Running several agents in parallel on a laptop makes it hard to know which one is working, which is blocked on you, and which has finished. Agent Control shows them as a small office: working agents at their desks, agents that need you lined up at your door, and finished ones waiting for your review, then asleep until you close them out.

## Status

Usable day to day for watching agents. It does not yet answer for you.

| Stage | What | State |
| --- | --- | --- |
| 0 | Listen: capture what Claude Code really reports | Done for VS Code. The Claude desktop app is not yet observed. |
| 1 | The engine: hook events in, a list of agents out | Done |
| 2 | Menu bar item and popout | Done |
| 3 | The office (full window) | Done, except the walk animation |
| 4 | Launch and the calendar of recurring tasks | Done: launch opens VS Code with the task typed in |
| 5 | Answer from the app | Not started |
| 6 | Recurring tasks that start themselves | Not started |
| 7 | Jira status and people | Ticket status done, read-only. People not started. |

## Install

Requires macOS, Rust, Node, and Claude Code.

```sh
./scripts/install.sh
```

That builds the app, puts it in `/Applications`, and starts it. Look for a row of dots in the menu bar, one per agent: red is waiting on feedback, navy is working, a half-filled navy dot has finished and waits for your review, and a grey ring is dormant. Active agents sit together on the right. Control-Option-G opens the popout from anywhere, which helps when the menu bar is too full to show the dots. Opening the app again shows the full window.

The app needs the capture hook from `spikes/stage0` in your Claude Code settings. It does not install it for you yet.

### Settings

`~/.ground-control/settings.json`, all optional:

| Key | Default | Meaning |
| --- | --- | --- |
| `wording` | `true` | Let Claude Haiku write short titles, result lines and phrasing, through your Claude Code login. |
| `jira_site` | unset | Your Jira address, such as `https://example.atlassian.net`. Turns on read-only ticket status. Needs `ATLASSIAN_EMAIL` and `ATLASSIAN_API_TOKEN` in the environment or in the `env` block of your Claude Code settings. |
| `select_session` | `false` | When opening an agent, also ask VS Code to select its session tab. Off until that link is shown not to start a second copy of a live session. |

## The terminal view

```sh
cargo test
cargo run -p gc-cli             # the office right now
cargo run -p gc-cli -- help
```

It prints something like this (sample data):

```
AGENT CONTROL  10:15    1 waiting on feedback · 2 working · 1 to review · 0 dormant · 21 in the back room

YOUR DOOR
   1 Otto   Fix onboarding flicker                    QUESTION · 11 min
        Two fixes work. Do you want the quick patch today, or the proper refactor?
        a) Quick patch  6 lines. Ships today.
        b) Proper refactor  About 140 lines. Removes the cause.

DESKS
   1 Otto   Fix onboarding flicker                    web              at your door
   2 Silas  Compare PDF export libraries              docs             working 9 min  fetch pptr.dev
   4 Juno   Billing webhook tests                     api              working 26 min  write dispute.test.ts
   6 Wren   Review PR #214                            mobile           to review, done 10:12  The review is posted.
```

## How it works

Claude Code reports events through [hooks](https://code.claude.com/docs/en/hooks.md): a prompt was sent, a tool is about to run, permission is needed, the turn ended. A small report-only hook appends each event to a local log. The engine in `crates/gc-core` replays that log into a list of agents with desks and states. Claude Code's own `claude agents --json` confirms which sessions are still alive.

Everything stays on your Mac. Captures hold prompts, commands and file contents, so they are never committed here.

## Where things are

- `app`: the Mac app (Tauri). `app/ui` is the interface, `app/src-tauri` the shell and background loops.
- `crates/gc-core`: the engine and its tests. The whole state model is `Office::apply`.
- `crates/gc-runtime`: logs, the roll call, Haiku wording, Jira, recurring tasks, opening VS Code.
- `crates/gc-cli`: `gc`, the office in a terminal
- `scripts/install.sh`: build, install and start the app
- `spikes/stage0`: the capture hook
- `docs/DECISIONS.md`: what has been decided
- `docs/findings/stage-0.md`: what Claude Code reports, as observed
- `ground-control-handoff`: the original design handoff
