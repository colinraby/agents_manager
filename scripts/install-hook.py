#!/usr/bin/python3
"""Registers Agent Control's capture hook in your Claude Code settings.

The app hears from Claude Code through one small report-only hook. This script
copies that hook to ~/.ground-control and adds it to ~/.claude/settings.json
for every event the app listens to.

    python3 scripts/install-hook.py            shows what it would change
    python3 scripts/install-hook.py --apply    backs up your settings, then changes them
    python3 scripts/install-hook.py --remove   takes the hook out again

Nothing is changed without --apply or --remove. Your other settings and hooks
are kept as they are. Running it twice changes nothing the second time.
"""
import argparse
import json
import os
import shutil
import sys
import time

# Every event the app listens to.
EVENTS = [
    "SessionStart", "SessionEnd", "UserPromptSubmit", "PreToolUse", "PostToolUse",
    "PostToolUseFailure", "PermissionRequest", "PermissionDenied", "Notification",
    "Stop", "StopFailure", "SubagentStart", "SubagentStop", "Elicitation",
    "ElicitationResult", "PreCompact", "PostCompact", "MessageDisplay",
]
HOOK_NAME = "capture-hook.py"


def find_python():
    """A Python 3 that stays put. The system one does not move when tools update."""
    if os.access("/usr/bin/python3", os.X_OK):
        return "/usr/bin/python3"
    found = shutil.which("python3")
    if not found:
        sys.exit("Python 3 was not found. Install it, or pass --python with its full path.")
    return os.path.realpath(found)


def is_ours(group):
    """True for a hook group that runs the capture hook, wherever it was installed."""
    for hook in group.get("hooks", []) if isinstance(group, dict) else []:
        text = " ".join([str(hook.get("command", ""))] + [str(a) for a in hook.get("args", [])])
        if HOOK_NAME in text:
            return True
    return False


def main():
    parser = argparse.ArgumentParser(description="Register Agent Control's capture hook with Claude Code.")
    parser.add_argument("--apply", action="store_true", help="make the change (a backup is kept)")
    parser.add_argument("--remove", action="store_true", help="take the hook out of your settings")
    parser.add_argument("--python", help="full path of the Python 3 that should run the hook")
    args = parser.parse_args()
    if args.apply and args.remove:
        sys.exit("Use --apply or --remove, not both.")

    home = os.path.expanduser("~")
    source = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "spikes", "stage0", HOOK_NAME)
    data_dir = os.path.join(home, ".ground-control")
    target = os.path.join(data_dir, HOOK_NAME)
    # If the settings file is a link, the file it points to is the one changed.
    settings_path = os.path.realpath(os.path.join(home, ".claude", "settings.json"))
    python = args.python or find_python()

    settings = {}
    if os.path.exists(settings_path):
        try:
            with open(settings_path, encoding="utf-8") as handle:
                settings = json.load(handle)
        except ValueError as error:
            sys.exit("%s is not valid JSON (%s). Nothing was changed. Fix it first." % (settings_path, error))
        if not isinstance(settings, dict):
            sys.exit("%s does not hold a JSON object. Nothing was changed." % settings_path)
    hooks = settings.get("hooks") or {}
    if not isinstance(hooks, dict):
        sys.exit("The \"hooks\" entry in %s is not an object. Nothing was changed." % settings_path)

    have = [e for e in EVENTS if any(is_ours(g) for g in hooks.get(e, []) or [])]
    missing = [e for e in EVENTS if e not in have]
    entry = {"hooks": [{"type": "command", "command": python, "args": ["-I", target], "async": True, "timeout": 10}]}

    if args.remove:
        if not have:
            print("The capture hook is not in %s. Nothing to remove." % settings_path)
            return
        backup = save(settings_path, settings, lambda: strip(hooks))
        print("Removed the capture hook from %d events. Your old settings are in %s" % (len(have), backup))
        print("Captured events stay in %s until you delete that folder." % data_dir)
        return

    print("Hook script:  %s" % target)
    print("Run with:     %s -I" % python)
    print("Settings:     %s" % settings_path)
    script_current = os.path.exists(target) and same(source, target)
    if not missing and script_current:
        print("\nThe capture hook is already registered for all %d events. Nothing to do." % len(EVENTS))
        return
    if missing:
        print("\nEvents to add (%d): %s" % (len(missing), ", ".join(missing)))
        print("Each gets this entry, which reports the event and never changes what a session does:")
        print("  " + json.dumps(entry))
    if have:
        print("\nAlready registered (%d): %s" % (len(have), ", ".join(have)))
    if not script_current:
        print("\nThe hook script would be %s from this repo's copy." % ("updated" if os.path.exists(target) else "installed"))
    if not missing:
        print("Your settings file would not be touched.")
    if not args.apply:
        print("\nNothing was changed. Run again with --apply to make the change.")
        return

    os.makedirs(data_dir, mode=0o700, exist_ok=True)
    # Swapped in whole, so a session that reports at this moment still finds a complete script.
    shutil.copyfile(source, target + ".new")
    os.chmod(target + ".new", 0o700)
    os.replace(target + ".new", target)
    if missing:
        def add():
            for event in missing:
                hooks.setdefault(event, [])
                hooks[event].append(json.loads(json.dumps(entry)))
            settings["hooks"] = hooks
        backup = save(settings_path, settings, add)
        print("\nDone. Added the hook to %d events." % len(missing))
        if backup:
            print("Your old settings are in %s" % backup)
    else:
        print("\nDone. Updated the hook script.")
    print("Sessions that are already running pick it up without a restart.")


def strip(hooks):
    for event in list(hooks):
        groups = hooks[event]
        if isinstance(groups, list):
            hooks[event] = [g for g in groups if not is_ours(g)]
            if not hooks[event]:
                del hooks[event]


def same(a, b):
    with open(a, "rb") as one, open(b, "rb") as two:
        return one.read() == two.read()


def save(path, settings, change):
    """Keeps a copy of the file as it was, then writes the changed settings in one step."""
    backup = None
    if os.path.exists(path):
        backup = "%s.bak-agent-control-%s" % (path, time.strftime("%Y%m%d-%H%M%S"))
        shutil.copy2(path, backup)
    change()
    os.makedirs(os.path.dirname(path), exist_ok=True)
    temporary = path + ".agent-control-tmp"
    with open(temporary, "w", encoding="utf-8") as handle:
        json.dump(settings, handle, indent=2, ensure_ascii=False)
        handle.write("\n")
    if backup:
        shutil.copymode(backup, temporary)
    else:
        os.chmod(temporary, 0o600)
    os.replace(temporary, path)
    return backup


if __name__ == "__main__":
    main()
