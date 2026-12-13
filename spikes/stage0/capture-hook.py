#!/usr/bin/python3
"""Ground Control, Stage 0: capture hook.

Report-only. Claude Code runs this on hook events and passes the event JSON on
stdin. The script appends one line per event to a local JSONL file and prints
nothing, so it cannot change what a session does. It is registered with
"async": true, so a session never waits for it.

Captures stay on this Mac in ~/.ground-control/capture (mode 0700). They hold
prompts, commands and file contents. Never commit them: this repo is public.
"""
import json
import os
import subprocess
import sys
import time

CAPTURE_DIR = os.path.expanduser("~/.ground-control/capture")
MAX_STR = 4000  # long strings (file contents, big outputs) are cut to this
MAX_LIST = 200

# Values are recorded only for these. Other CLAUDE*/VSCODE* variables are
# recorded by name alone, because some hold tokens.
ENV_VALUES = (
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_REMOTE",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_MESSAGING_SOCKET",  # a socket path; the token beside it is not recorded
    "CLAUDE_AGENT_SDK_VERSION",
    "CLAUDE_PID",
    "CLAUDE_PROJECT_DIR",
    "TERM_PROGRAM",
    "VSCODE_PID",
    "__CFBundleIdentifier",
)
# The process chain tells us which app hosts the session. It does not change
# mid-session, so it is only walked on these events.
CHAIN_EVENTS = ("SessionStart", "UserPromptSubmit", "Stop", "SessionEnd")


def trim(value):
    if isinstance(value, str):
        if len(value) > MAX_STR:
            return value[:MAX_STR] + "...[+%d chars]" % (len(value) - MAX_STR)
        return value
    if isinstance(value, list):
        return [trim(v) for v in value[:MAX_LIST]]
    if isinstance(value, dict):
        return {k: trim(v) for k, v in value.items()}
    return value


def process_chain(pid, depth=7):
    chain = []
    for _ in range(depth):
        try:
            out = subprocess.run(
                ["/bin/ps", "-o", "ppid=,comm=", "-p", str(pid)],
                capture_output=True, text=True, timeout=1,
            ).stdout.strip()
        except Exception:
            break
        if not out:
            break
        parts = out.split(None, 1)
        chain.append({"pid": pid, "comm": parts[1] if len(parts) > 1 else ""})
        try:
            pid = int(parts[0])
        except ValueError:
            break
        if pid <= 1:
            break
    return chain


def main():
    # Sessions that Ground Control starts for its own use mark themselves so
    # they never show up as agents.
    if os.environ.get("GROUND_CONTROL_INTERNAL"):
        return
    raw = sys.stdin.read()
    try:
        event = json.loads(raw)
    except Exception:
        event = {"_unparsed": raw[:MAX_STR]}

    record = {
        "ts": time.time(),
        "ppid": os.getppid(),
        "env": {k: os.environ[k] for k in ENV_VALUES if k in os.environ},
        "env_names": sorted(
            k for k in os.environ
            if k.startswith(("CLAUDE", "VSCODE", "ANTHROPIC")) or k in ENV_VALUES
        ),
        "event": trim(event),
    }
    if isinstance(event, dict) and event.get("hook_event_name") in CHAIN_EVENTS:
        record["chain"] = process_chain(os.getppid())

    os.makedirs(CAPTURE_DIR, mode=0o700, exist_ok=True)
    path = os.path.join(CAPTURE_DIR, time.strftime("events-%Y%m%d.jsonl"))
    line = (json.dumps(record, separators=(",", ":")) + "\n").encode("utf-8")
    # One write on an O_APPEND descriptor keeps lines whole when several
    # sessions report at the same moment.
    fd = os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
    try:
        os.write(fd, line)
    finally:
        os.close(fd)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        pass  # a capture failure must never surface in a session
