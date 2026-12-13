# Stage 0 findings: what Claude Code really reports

Observed on 2026-12-13 with Claude Code 2.1.346 in the VS Code extension, using the capture hook in `spikes/stage0`. This note records field names and behaviour only. No captured content is kept in the repo.

Status words: **Seen** means observed in a real capture. **Docs only** means the documentation says so and it has not been observed here yet.

## Seen

| Finding | Detail |
| --- | --- |
| A running session picks up new hooks without a restart. | The session that edited `~/.claude/settings.json` reported its next tool call. |
| Every event carries the same base fields. | `session_id`, `transcript_path`, `cwd`, `scratchpad_dir`, `prompt_id`, `permission_mode`, `effort.level`, `hook_event_name`. |
| `PreToolUse` | Adds `tool_name`, `tool_input`, `tool_use_id`. |
| `PostToolUse` | Adds `tool_response` and `duration_ms` to the above. |
| Bash calls describe themselves. | `tool_input.description` is a short human sentence. It makes a good live action line with no model call. |
| `UserPromptSubmit` | Adds `prompt`. It also fires for turns Claude Code starts itself, such as `<task-notification>` blocks, so a prompt starting with `<` must not become a task title. |
| `Stop` | Adds `last_assistant_message`, `stop_hook_active`, `background_tasks` and `session_crons`. A non-empty `background_tasks` means work is still running after the turn ended. |
| `MessageDisplay` | Adds `turn_id`, `message_id`, `index`, `final` and `delta`, where `delta` is the assistant's own text. This is not in the handoff. It means digests can quote the agent's words instead of reconstructing them. Volume was low (a few events per turn). |
| The surface is in the hook's environment. | `CLAUDE_CODE_ENTRYPOINT` is `claude-vscode` in the VS Code extension. The payload itself has no surface field. |
| Other useful environment values | `CLAUDE_PID` (the session's process), `CLAUDE_CODE_SESSION_ID`, `VSCODE_PID`, `__CFBundleIdentifier`. |
| VS Code sessions bind an inbox socket. | `CLAUDE_CODE_MESSAGING_SOCKET` is set. This keeps cross-session messaging open as a route for notes later. |
| The roll call lists interactive sessions. | `claude agents --json` returns `sessionId`, `name`, `cwd`, `pid`, `kind`, `status` (`busy` or `idle`) and `startedAt` for every live session, including ones that never fired a hook. It did not return `state` or `waitingFor` for interactive sessions. |
| `Interrupt` is not a hook event in this build. | The settings schema for 2.1.346 does not list it, so it is not registered. |

## Sessions, permissions and launching (observed later the same day)

| Finding | Detail |
| --- | --- |
| `SessionStart` | `source` was `startup` every time in VS Code, including for tabs that reopen old conversations. |
| `SessionEnd` | `reason` was `other` every time. |
| VS Code starts and ends short sessions constantly. | Opening a Claude Code tab starts a session, and some end within a second. Because a desk is only given on a prompt or a tool call, none of this churn reaches the office. |
| `PermissionDenied` | Carries `tool_name`, `tool_input`, `tool_use_id` and a `reason`. Seen when auto mode's classifier refused a command, not when a person pressed Deny. |
| `PostToolUseFailure` | Carries `error`, `is_interrupt` and `duration_ms`. |
| The launch link goes to the last active VS Code window. | `vscode://anthropic.claude-code/open?prompt=...` typed the draft into a new Claude Code tab in whichever window was last in front, without sending it. With several windows open that was the wrong project. |
| `open -a "Visual Studio Code" <folder>` did not bring up the folder's window. | VS Code's bundled command-line tool (`.../Contents/Resources/app/bin/code <folder>`) did, creating the window when there was none. Sending the link after that reached the right window. |
| VS Code asks before a window takes the link for the first time. | "Allow 'Claude Code for VS Code' extension to open this URI?" with a "Do not ask me again" box. |

Still not observed: a permission prompt answered by a person, `AskUserQuestion`, `/clear`, and anything from the Claude desktop app's Code tab.

## The Claude desktop app's Chat and Cowork

A question asked in the desktop app's Chat tab produced no events and no entry in the roll call. Chat is not Claude Code: the documentation says "In the Claude Desktop app, Claude Code is the Code tab. The app also has chat and Cowork", and describes no local API, socket, log or status endpoint for Chat or claude.ai conversations. Cowork takes its configuration from the claude.ai account, not from `~/.claude`. So chats cannot be shown as agents with any documented signal. The Code tab should report like any Claude Code session, which is still to be confirmed.

## Calling Haiku for wording

| Finding | Detail |
| --- | --- |
| The existing Claude login works for one-off calls. | `claude -p --model haiku "<prompt>" < /dev/null` returned in about 3 seconds. No API key is needed. |
| Standard input must be closed. | Without `< /dev/null` the call waits 3 seconds for piped input first. |
| `--bare` cannot be used. | It skips hooks and starts in half a second, but it does not see the login and answers "Not logged in". |
| These calls stay out of the office. | A call started with `GROUND_CONTROL_INTERNAL=1` was ignored by the capture hook and the engine. |

At about 3 seconds a call, wording has to be filled in after the state has already changed, and only at turn boundaries, not on every tool call.

## Consequences already built into the engine

- A session gets a desk at its first `UserPromptSubmit` or `PreToolUse`, never at `SessionStart`.
- A turn that ends with background work running stays Working.
- A session missing from the roll call has left its desk. A session the roll call calls idle has finished its turn, even if `Stop` was missed.
- Parallel tool calls arrive within milliseconds, so a new `PreToolUse` only ends a wait after 1.5 seconds.

## Docs only, still to observe

| Question | Why it matters |
| --- | --- |
| `PermissionRequest` payload, and whether it carries `tool_use_id` | Matching a permission to the tool call that resolves it. |
| What follows an allow and a deny in VS Code | The docs name no event for a denial. |
| `PreToolUse` for `AskUserQuestion` | The question and its choices on the card. |
| `SessionStart` and `SessionEnd` in VS Code: when they fire, and with which `source` and `reason` | An agent leaves its desk when its session closes. A window reload must not look like a close. |
| Session identity across `/clear`, resume and compact | Whether one piece of work keeps one desk. |
| `Notification` types and timing in VS Code | Used only as a fallback signal. |
| Subagent events: `agent_id` on tool events | Subagents must count as the parent's work. |
| Everything in the Claude desktop app's Code tab | Whether its sessions report the same way, and what `CLAUDE_CODE_ENTRYPOINT` says there. |
| The jump link with several VS Code windows open | `vscode://anthropic.claude-code/open?session=<id>` resumes from the folder open in VS Code. Which window receives it is untested. |

## The capture hook

Installed in `~/.claude/settings.json` as an async command hook on 18 events. It appends one line per event to `~/.ground-control/capture/events-YYYYMMDD.jsonl` (owner-only). Long strings are cut to 4,000 characters. A backup of the settings file from before the change is beside it. See `spikes/stage0/README.md` for how to remove it.
