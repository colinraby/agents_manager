# Agent Control

A Mac menu bar app for watching and steering many Claude Code agents at once. Working agents sit at desks, agents that need the owner line up at the door, finished ones wait for the owner's review and then sleep until closed out. Repo name is `agents_manager`. The app is called Agent Control. It was called Ground Control while it was being designed, which is why the handoff folder, the data folder `~/.ground-control` and the `GROUND_CONTROL_INTERNAL` marker still carry that name. Renaming the data folder means changing the hook path in the owner's Claude Code settings, so it waits for their say-so.

Read these before changing anything:

- `docs/DECISIONS.md`: what the owner has decided. These are requirements.
- `docs/findings/stage-0.md`: what Claude Code really reports on this machine, and what is still unverified.
- `ground-control-handoff/HANDOFF.md`: the original brief. Where it disagrees with `docs/DECISIONS.md`, the decisions win.
- The plan, with a clickable mock and the build stages: a private page of the owner's. Its link is in `CLAUDE.local.md`, which is kept out of the repo.

## Rules

- **This repo is public. Never commit real hook captures.** They contain prompts, commands and file contents. They live in `~/.ground-control/capture` and are gitignored. Tests use made-up events only.
- **Nothing that identifies the owner's work goes in the repo.** Examples in code, tests, docs, commit messages and pull requests use made-up task names, project names, folder names and ticket keys (`DEV-12`), never the owner's real ones. Private links live in `CLAUDE.local.md`, which is gitignored. Commits use the owner's GitHub no-reply address, so check `git config user.email` before the first commit in a new clone.
- **Hooks are report-only** (`"async": true`, no output) until the "answer from the app" stage. Show the owner the exact change to `~/.claude/settings.json` before making it, and keep a backup.
- **Do not read session transcripts for state.** Their format is internal to Claude Code. Use hook payloads and `claude agents --json`.
- **Re-check the Claude Code docs before relying on a hook detail.** They change often. Record what you verified in `docs/findings/`.
- **The state model is `crates/gc-core/src/office.rs`.** Every rule has a test in `crates/gc-core/tests/office.rs`. Change a rule and its test together.
- **Never assume a fixed number of agents.** A desk number and a name are an agent's identity; nothing may depend on its position in a sorted list.
- **The design files are references.** Build real components from `ground-control-handoff/design`; do not ship the static HTML.
- Sessions the app starts for itself set `GROUND_CONTROL_INTERNAL=1` so they never appear as agents.

## Layout

| Path | What it is |
| --- | --- |
| `crates/gc-core` | The engine: hook events in, an office of agents out. No windows, no network, no clock. |
| `crates/gc-runtime` | What the engine needs from the machine: logs, the roll call, Haiku wording, Jira (read-only), recurring tasks, which repository a folder is in, opening VS Code. |
| `crates/gc-cli` | `gc`, the office in a terminal. Proves the engine against live sessions and replays logs. |
| `app/src-tauri` | The app shell: menu bar item, windows, the background loops, the commands the interface calls. |
| `app/ui` | The interface: plain HTML, CSS and JavaScript, no build step. `mock.js` lets the pages open in a browser with sample data. |
| `scripts/install.sh` | Builds the app, installs it to `/Applications`, restarts it. |
| `spikes/stage0` | The capture hook used to learn what Claude Code reports. |
| `ground-control-handoff` | The design handoff, unmodified apart from one private link taken out. |
| `docs` | Decisions and findings. |

## How a fact reaches the screen

Everything the app knows is a line in a log under `~/.ground-control`: hook events in `capture/`, and app records (close-outs, renames, ticket links, Haiku wording, Jira status, which project a folder belongs to) in `app-events.jsonl`. `Office::apply` replays them. The app never keeps state the logs cannot rebuild, so add a new kind of fact as a new record, not as a field set from the side.

## Interface rules

- Text from an agent is untrusted. Put it through `GC.esc` before it goes into the page. The pages run under a content security policy with no inline scripts.
- Cards are patched by key (`GC.patch`), and live action lines and durations are filled in place, so a tool call does not restart a robot's animation. Keep volatile text out of a card's markup.
- To check a page without the app, open `app/ui/office.html` or `popout.html` in a browser. It loads `mock.js`.

## Commands

```sh
cargo test                      # every rule in the state model, plus scheduling and Jira guards
cargo run -p gc-cli             # the office right now, from ~/.ground-control
cargo run -p gc-cli -- help     # watch, backroom, close, rename, link, jira, wording, launch, replay
./scripts/install.sh            # rebuild the app, install it to /Applications, restart it
```

A release build must keep `strip = false` in the root `Cargo.toml`. On current macOS, stripping leaves the build's own procedural-macro libraries unloadable.
