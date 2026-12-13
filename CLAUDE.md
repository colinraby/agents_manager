# Ground Control

A Mac menu bar app for watching and steering many Claude Code agents at once. Working agents sit at desks, agents that need the owner line up at the door, finished ones sleep until closed out. Repo name is `agents_manager`; the app is called Ground Control (working title).

Read these before changing anything:

- `docs/DECISIONS.md`: what the owner has decided. These are requirements.
- `docs/findings/stage-0.md`: what Claude Code really reports on this machine, and what is still unverified.
- `ground-control-handoff/HANDOFF.md`: the original brief. Where it disagrees with `docs/DECISIONS.md`, the decisions win.
- The plan, with a clickable mock and the build stages: a private page of the owner's. Its link is in `CLAUDE.local.md`, which is kept out of the repo.

## Rules

- **This repo is public. Never commit real hook captures.** They contain prompts, commands and file contents. They live in `~/.ground-control/capture` and are gitignored. Tests use made-up events only.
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
| `crates/gc-core` | The engine: hook events in, an office of agents out. No windows, no network. |
| `crates/gc-cli` | `gc`, the office in a terminal. Proves the engine against live sessions and replays logs. |
| `spikes/stage0` | The capture hook used to learn what Claude Code reports. |
| `ground-control-handoff` | The design handoff, unmodified. |
| `docs` | Decisions and findings. |

## Commands

```sh
cargo test                      # the state model's tests
cargo run -p gc-cli             # the office right now, from ~/.ground-control
cargo run -p gc-cli -- watch    # the same, refreshed every second
cargo run -p gc-cli -- help
```
