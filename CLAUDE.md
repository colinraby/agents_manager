# Agent Control

A Mac menu bar app for watching and steering many Claude Code agents at once. Working agents sit at desks, agents that need the owner line up at the door, finished ones wait for the owner's review and then sleep until closed out. Repo name is `agents_manager`. The app is called Agent Control. It was called Ground Control while it was being designed, which is why the handoff folder, the data folder `~/.ground-control` and the `GROUND_CONTROL_INTERNAL` marker still carry that name. Renaming the data folder means changing the hook path in the owner's Claude Code settings, so it waits for their say-so.

Read these before changing anything:

- `docs/DECISIONS.md`: what the owner has decided. These are requirements.
- `docs/findings/stage-0.md`: what Claude Code really reports on this machine, and what is still unverified.
- `ground-control-handoff/HANDOFF.md`: the original brief. Where it disagrees with `docs/DECISIONS.md`, the decisions win.
- The plan, with a clickable mock and the build stages: a private page of the owner's. Its link is in `CLAUDE.local.md`, which is kept out of the repo.

## Public project, personal setup

The owner wants two things at once. Both are requirements, and neither gives way to the other:

1. **The app works fully on the owner's own Mac.**
2. **The repo stays public, and a friend can copy it and set it up on their Mac the same way**, with none of the owner's personal information in it.

So everything is split in two:

| Goes in the repo | Stays on the person's Mac |
| --- | --- |
| Code, tests, docs, the hook script, the setup scripts | `~/.ground-control`: captures, app records, `settings.json`, `private-terms.txt` |
| Examples with made-up task names, folders and ticket keys (`DEV-12`) | Real task names, project and folder names, ticket prefixes, people, clients |
| The name of each setting and its default | Its value: the Jira address, credentials, project names and colours |
| | `CLAUDE.local.md`: private links and notes |
| | The git identity: commits here use a GitHub no-reply address |

What follows from that:

- **Anything that differs from person to person is a setting or a record, never a constant in code.** It is read from `~/.ground-control/settings.json` or from the logs, and each new key is documented in `README.md`.
- **Never rely on something only the owner's Mac has**: a path, where a tool is installed, an account. If setup needs a step on the person's Mac, put it in a script under `scripts/` and in the README's Install section, so a new person can follow it. `scripts/install-hook.py` is the example.
- **Changes go to `origin`, the public repo, through pull requests.** The owner also has a private archive of the first history. Never push there, and never copy from it.
- **In a new clone, before the first commit**: run `git config core.hooksPath .githooks`, and check that `git config user.email` is a no-reply address.
- **`scripts/check-private.sh` guards the door.** The git hooks run it before every commit and push. It refuses the home folder path, secret keys, and every pattern in `~/.ground-control/private-terms.txt`, in changes, file names, commit messages and author addresses. When the owner mentions a new project, client, person or ticket prefix, add it to that file. Never copy those words into the repo, a commit message, a pull request or a test.
- **Pull request text is not checked by the hooks.** Read it against the same rule before posting.

## Rules

- **This repo is public. Never commit real hook captures.** They contain prompts, commands and file contents. They live in `~/.ground-control/capture` and are gitignored. Tests use made-up events only.
- **Nothing that identifies the owner's work goes in the repo.** See "Public project, personal setup" above.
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
| `crates/gc-runtime` | What the engine needs from the machine: logs, the roll call, Haiku wording, Jira (read-only), recurring tasks, automation reports, which repository a folder is in, opening VS Code. |
| `crates/gc-cli` | `gc`, the office in a terminal. Proves the engine against live sessions and replays logs. |
| `app/src-tauri` | The app shell: menu bar item, windows, the background loops, the commands the interface calls. |
| `app/ui` | The interface: plain HTML, CSS and JavaScript, no build step. `mock.js` lets the pages open in a browser with sample data. |
| `scripts/install.sh` | Builds the app, installs it to `/Applications`, restarts it. |
| `scripts/install-hook.py` | Registers the capture hook in a person's Claude Code settings. Shows the change first and keeps a backup. |
| `scripts/check-private.sh`, `.githooks` | The guard that keeps personal details out of commits and pushes. |
| `spikes/stage0` | The capture hook used to learn what Claude Code reports. |
| `ground-control-handoff` | The design handoff, unmodified apart from one private link taken out. |
| `docs` | Decisions and findings. |

## How a fact reaches the screen

Everything the app knows is a line in a log under `~/.ground-control`: hook events in `capture/`, and app records (close-outs, renames, ticket links, Haiku wording, Jira status, which project a folder belongs to) in `app-events.jsonl`. `Office::apply` replays them. The app never keeps state the logs cannot rebuild, so add a new kind of fact as a new record, not as a field set from the side.

Two things are read from their own files instead, because something other than the app owns them: `recurring.json` (the person's saved recurring tasks) and `automations/*.json` (what programs that run by themselves last reported, see the README). The app reads automation reports as untrusted input and never writes them.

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
