# Stage 0: the capture hook

`capture-hook.py` records what Claude Code reports, so the engine is built on real payloads and not on guesses.

- It is report-only. It prints nothing and is registered with `"async": true`, so a session never waits for it and it cannot change what a session does.
- It appends one line per event to `~/.ground-control/capture/events-YYYYMMDD.jsonl`. The folder and files are readable only by the owner.
- Captures contain prompts, commands and file contents. **They must never be committed.** This repo is public.

## Install

1. Copy the script somewhere stable: `cp capture-hook.py ~/.ground-control/capture-hook.py`
2. Back up `~/.claude/settings.json`.
3. Add this entry under `hooks` for each event you want, with your own home path:

```json
"PreToolUse": [{ "hooks": [{ "type": "command", "command": "/usr/local/bin/python3",
  "args": ["-I", "/Users/you/.ground-control/capture-hook.py"], "async": true, "timeout": 10 }] }]
```

Events registered on the owner's machine: `SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `PostToolUseFailure`, `PermissionRequest`, `PermissionDenied`, `Notification`, `Stop`, `StopFailure`, `SubagentStart`, `SubagentStop`, `Elicitation`, `ElicitationResult`, `PreCompact`, `PostCompact`, `MessageDisplay`.

Running sessions pick the change up without a restart.

## Remove

Delete the `hooks` block from `~/.claude/settings.json`, or restore the backup. Delete `~/.ground-control` to remove the captures.

## Look at what was captured

```sh
cargo run -p gc-cli             # the office the captures produce
cargo run -p gc-cli -- backroom # live sessions that have not worked yet
```
