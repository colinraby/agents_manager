# Agent Control

A Mac menu bar app for watching and steering many Claude Code agents at once.

Running several agents in parallel on a laptop makes it hard to know which one is working, which is blocked on you, and which has finished. Agent Control shows them as a small office: working agents at their desks, agents that need you lined up at your door, and finished ones waiting for your review, then asleep until you close them out.

## Status

Usable day to day for watching agents. It does not yet answer for you.

| Stage | What | State |
| --- | --- | --- |
| 0 | Listen: capture what Claude Code really reports | Done for VS Code and for the Code tab of the Claude desktop app. The app's Chat and Cowork tabs report nothing. |
| 1 | The engine: hook events in, a list of agents out | Done |
| 2 | Menu bar item and popout | Done |
| 3 | The office (full window) | Done, except the walk animation |
| 4 | Launch and the calendar of recurring tasks | Done: launch opens VS Code with the task typed in |
| 5 | Answer from the app | Not started |
| 6 | Recurring tasks that start themselves | Not started |
| 7 | Jira status and people | Ticket status done, read-only. People not started. |

## Install

Requires macOS, Rust, Node, Python 3, VS Code and a recent Claude Code (built against 2.1.346).

**1. Build and start the app.**

```sh
./scripts/install.sh
```

That builds the app, puts it in `/Applications`, and starts it. Look for a row of dots in the menu bar, one per agent: red is waiting on feedback, navy is working, a half-filled navy dot has finished and waits for your review, and a grey ring is dormant. Active agents sit together on the right. Control-Option-G opens the popout from anywhere, which helps when the menu bar is too full to show the dots.

**2. Let the app hear from Claude Code.**

```sh
python3 scripts/install-hook.py            # shows what it would change
python3 scripts/install-hook.py --apply    # backs up your settings, then makes the change
```

This copies a small report-only hook to `~/.ground-control` and registers it in `~/.claude/settings.json` for the events the app listens to. It keeps your other settings and hooks, and `--remove` takes it out again. An agent gets a desk the first time it works after this.

**3. Optional: turn on Jira ticket status** with the `jira_site` setting below.

Everything the app learns stays in `~/.ground-control` on your Mac: what your agents reported, the names and colours you give your projects, your settings. None of it is in this repo, so your copy is set up the same way as anyone else's and holds only your own details.

### Settings

`~/.ground-control/settings.json`, all optional:

| Key | Default | Meaning |
| --- | --- | --- |
| `wording` | `true` | Let Claude Haiku write short titles, result lines and phrasing, through your Claude Code login. |
| `jira_site` | unset | Your Jira address, such as `https://example.atlassian.net`. Turns on read-only ticket status. Needs `ATLASSIAN_EMAIL` and `ATLASSIAN_API_TOKEN` in the environment or in the `env` block of your Claude Code settings. |
| `select_session` | `false` | When opening an agent, also ask VS Code to select its session tab. Off until that link is shown not to start a second copy of a live session. |

## Automations that report to the app

Some work runs by itself and never needs an agent: a scheduled script that drafts replies, a nightly backup check. Agent Control does not start or stop work like that. It shows what each automation reports, as a card on the calendar wall and a line in the popout, with a number when something waits for your review.

An automation reports by writing one small file each time it runs, `~/.ground-control/automations/<id>.json`:

```json
{ "name": "Inbox drafts", "to_review": 3, "unit": "drafts",
  "checked": 1767225600, "every": 300, "open": "https://example.com/drafts" }
```

| Key | Needed | Meaning |
| --- | --- | --- |
| `name` | yes | Shown on the card. |
| `to_review` | no | How many things wait for you. The card and the popout show the number. It is the automation's job to lower it as you deal with them. |
| `unit` | no | What is counted, in the plural, such as `drafts`. |
| `checked` | no | When the automation last checked, in seconds since 1970. Without it, the file's own time is used. |
| `every` | no | Seconds between checks. With it, the card says so when about three checks in a row were missed. |
| `open` | no | A web page for the review, behind the card's Open button. Only `https://` and `http://` links are accepted. |
| `note` | no | One short line shown on the card. |

Write the file in one step: write a temporary file, then rename it, so the app never reads half a report. Delete the file to take the card down. The app reads the folder every few seconds and keeps no copy. A report that is malformed or larger than 16 KB is left out.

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

## Changing the code

This is a public repo, so nothing personal belongs in it: no real task names, project or folder names, ticket keys, home folder paths, email addresses or captures. Examples use made-up ones.

A guard checks this before every commit and push. Turn it on once in your clone:

```sh
git config core.hooksPath .githooks
```

It always refuses your home folder path and common secret keys. Add your own private words, one pattern per line, to `~/.ground-control/private-terms.txt`: your email address, your projects, your clients, your ticket prefixes. That file stays on your Mac. To check by hand, run `scripts/check-private.sh` for what is staged, or `scripts/check-private.sh --all` for the whole history.

## Where things are

- `app`: the Mac app (Tauri). `app/ui` is the interface, `app/src-tauri` the shell and background loops.
- `crates/gc-core`: the engine and its tests. The whole state model is `Office::apply`.
- `crates/gc-runtime`: logs, the roll call, Haiku wording, Jira, recurring tasks, automation reports, opening VS Code.
- `crates/gc-cli`: `gc`, the office in a terminal
- `scripts/install.sh`: build, install and start the app
- `scripts/install-hook.py`: register the capture hook with Claude Code
- `scripts/check-private.sh` and `.githooks`: keep personal details out of commits
- `spikes/stage0`: the capture hook
- `docs/DECISIONS.md`: what has been decided
- `docs/findings/stage-0.md`: what Claude Code reports, as observed
- `ground-control-handoff`: the original design handoff
