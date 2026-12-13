# Ground Control: handoff for implementation

A Mac app for watching and steering many Claude Code agents at once. This file is the context for a Claude Code session that will build it. Read it top to bottom once, then open `design/office-light.html` and `design/popout-light.html` in a browser.

Working title is "Ground Control". Colin has not confirmed the name.

## 1. The problem

Colin runs several Claude Code agents in parallel on one Mac, mostly in the VS Code extension and sometimes in the Claude desktop app's Code tab. With multiple monitors he tiles VS Code windows. On a laptop he cannot see them all, so he loses track of which agent is working, which is blocked on him, and which has finished.

He wants one place, open all day, that shows every agent and makes switching context between them cheap. It should feel like managing a small team, not like reading a process list.

## 2. What is decided, what is not

Treat the first list as requirements. Treat the second as defaults that came out of design and can change. Ask Colin before building on anything in the third.

**Confirmed by Colin**

- Three states, with these names: **Working**, **Waiting on feedback**, **Not working**. Definitions are in section 4.
- The full window is an office: working agents are at their desks, agents waiting on feedback line up at his door.
- The menu bar popout uses staff cards, not the office. It will be the most used surface.
- Agents are little robot characters, each one different, with clearly different animations for working versus waiting.
- The number of agents is dynamic. They appear when launched and go away when closed out. Never assume a fixed roster.
- It must be easy to tell which task is which. Things that drift around the screen hurt that.
- Close-out rule: an agent that has finished stays until Colin closes it out by hand, unless it is linked to Jira, in which case it closes out automatically when all linked tickets are Done.
- Palette and type come from colinraby.com: red, white, and navy, with the site's dark-mode equivalents. Both modes are needed.
- It has to work on a single laptop screen, and scale from menu bar popout to partial window to full screen.
- Jira comes later: the same app should eventually show what each person in the company is working on, from Jira. Agent cycles are minutes, people cycles are days.

**Design defaults, not yet confirmed**

- The name "Ground Control".
- Each agent gets an auto-assigned short name (Otto, Ada, Juno, Silas, Wren, Pax in the mock) and one of the six robot designs at launch. The task title is still the primary label.
- Each agent owns a numbered desk for its whole life. When it goes to the door, its desk stays in place and reads "At your door". Clicking either highlights both. This is how the office keeps tasks easy to tell apart even though robots move between desk and door.
- Not-working agents stay at their own desk, asleep, rather than moving to a separate review area. Colin was asked and has not answered.
- Eight desks in the mock. The real app needs a rule for more (scroll, smaller desks, or a second room).
- Waiting-on-feedback agents are tagged as either a Question or a Permission.
- The briefing panel content: "since you last looked", the question with its options, "next in line".
- Keyboard hints shown in the mock (L launch, A and B to answer, R reply, N next).

**Open, needs Colin**

- Tech stack (section 8 has a recommendation).
- How much the app should act versus observe in v1 (section 7).
- Where a new agent launched from the app should run: VS Code, a background CLI session, or the desktop app.
- What counts as "waiting on feedback" when Claude ends a turn with a plain-text question instead of a tool-based question (section 5).

## 3. Surfaces

All three read from the same list of agents.

### 3.1 Menu bar item

A row of small dots, one per desk in desk order, plus a red count of agents waiting on feedback. Red dot is waiting on feedback, navy is working, grey ring is not working, faint ring is an open desk. The point is to read the team without opening anything.

### 3.2 Popout (staff cards)

Reference: `design/popout-light.html`, `design/popout-dark.html`. About 380 px wide.

- Cards stay in desk order.
- Waiting-on-feedback agents are at the top. The first is expanded with its question and answer buttons. The others are collapsed to one row with a preview, and clicking one swaps which is expanded.
- Working agents show task title, agent name, and the current action as a live line.
- Not-working agents show a Close out button, or a Jira tag if linked.
- Footer: Launch agent, Open full window.

### 3.3 Full window (the office)

Reference: `design/office-light.html`, `design/office-dark.html`, and the four `office-briefing-*.html` variants. Designed at 1280 by 840.

- **Your door** (left column): the line of agents waiting on feedback, longest wait first, each with name, task, kind (Question or Permission), and wait time.
- **Desks** (grid): one desk per agent, plus open desks.
  - Working: robot at the desk, monitor lit, current action under the task title.
  - Not working: robot asleep, monitor off, "Done 10:12, review it" or "Closes with APP-231".
  - Away: empty seat, name and task dimmed, "At your door".
  - Open: dashed outline, "Launch an agent".
- **Briefing** (right panel): one-on-one with the selected agent. Colin called the one-on-one view the closest thing to what he wants, so it stays central.
  - Header: desk number, state, robot, name, task title, repo and launch time, Jira link if any.
  - "Since you last looked": a short digest of what happened since Colin last opened this agent.
  - State block:
    - Waiting on feedback: the question in the agent's words, the options with one-line tradeoffs, and a free-text reply.
    - Working: current action, progress in the agent's words, Send a note, Tap on the shoulder (interrupt).
    - Not working: summary of the result, the close-out note, Open the result, Close out.
  - "Next in line": jumps to the next agent waiting on feedback.

The mock does not animate the walk between desk and door. The real app should, briefly, so the move is legible.

## 4. State model

| State | Meaning | Where the robot is | Colour |
| --- | --- | --- | --- |
| Working | Claude is running a turn: thinking, calling tools, editing. | At its desk, monitor lit | Navy |
| Waiting on feedback | Claude cannot continue without Colin: it asked a follow-up question mid-task, or it needs permission to do something. | In line at the door | Red |
| Not working | The turn is over and nothing is pending. Usually the task is complete and waiting for Colin's review. | At its desk, asleep | Grey outline |

Transitions:

- Launch: agent takes the lowest open desk, starts Working when its first prompt is submitted.
- Working to Waiting on feedback: a permission prompt or a question appears.
- Waiting on feedback to Working: Colin answers.
- Working to Not working: Claude finishes responding with nothing pending.
- Not working to Working: Colin sends a new prompt.
- Not working to closed: Colin presses Close out, or every linked Jira ticket is Done. The desk becomes open.

Colin's words on close-out: when he confirms a task is actually done he closes the bot out manually, or if it is tied to a Jira ticket it can be moved to done automatically when the connected Jira tickets are all done.

## 5. Mapping states to Claude Code signals

The plan is to drive everything from Claude Code hooks. The hook facts below were read from the docs on 2026-12-12. Re-check them, because Claude Code changes often.

Hook reference: https://code.claude.com/docs/en/hooks.md

Facts from the docs:

- Hooks are configured in `~/.claude/settings.json` (user), `.claude/settings.json` (project), or `.claude/settings.local.json`. The hooks reference says hooks run in the terminal, IDE extensions, the desktop app, and cloud sessions. The VS Code settings page says hooks are Claude Code settings the extension shares with the CLI.
- Every hook receives `session_id`, `transcript_path`, `cwd`, `permission_mode`, and `hook_event_name`. Tool events add `tool_name`, `tool_input`, `tool_use_id`.
- Hook types include `command` and `http`. An HTTP hook POSTs the event JSON to a URL. Connection failures and non-2xx responses are non-blocking errors. Command hooks can set `async: true`.
- `UserPromptSubmit` input includes the `prompt` text, and `session_title` when a custom title is set.
- `PermissionRequest` fires when Claude Code is about to ask for permission. Input has `tool_name`, `tool_input`, and optional `permission_suggestions`.
- A question from Claude arrives as a `PreToolUse` event with `tool_name` `AskUserQuestion` and a `questions` array.
- `Notification` has a `notification_type`, including `permission_prompt`, `idle_prompt`, `elicitation_dialog`, `agent_needs_input`, and `agent_completed`. The `permission_prompt` notification runs about six seconds after a prompt starts waiting, so do not rely on it for the first signal.
- `Stop` fires when Claude finishes responding and includes `last_assistant_message`. `StopFailure` fires when a turn ends on an API error. `Interrupt` fires when an interrupt ends the turn.
- `SessionStart` has a `source` of `startup`, `resume`, `clear`, `compact`, or `fork`. `SessionEnd` has a `reason`.
- `SubagentStart` and `SubagentStop` fire for subagents inside a session.

Proposed mapping (verify each line with real payloads before trusting it):

| Signal | Effect |
| --- | --- |
| `SessionStart` with source `startup`, `resume`, or `fork` | Register the session. Assign a desk and a robot if it is new. |
| `UserPromptSubmit` | State becomes Working. If this is the first prompt, use it as the task title until something better exists. |
| `PreToolUse`, `PostToolUse` | Still Working. Update the current action from `tool_name` and `tool_input` (file path, command). |
| `PermissionRequest` | State becomes Waiting on feedback, kind Permission. Show the tool and input. |
| `PreToolUse` with `tool_name` `AskUserQuestion` | State becomes Waiting on feedback, kind Question. Show the questions and options. |
| `Elicitation` | State becomes Waiting on feedback, kind Question (an MCP server wants input). |
| `PostToolUse` after either of the above | Back to Working. |
| `Stop` | State becomes Not working. Store `last_assistant_message` as the result summary. |
| `StopFailure`, `Interrupt` | State becomes Not working, flagged as stopped early. |
| `SessionEnd` | The process ended. Keep the agent at its desk as Not working until close-out. |

Known gap: Claude often ends a turn by asking a question in plain text. That is a `Stop`, so the mapping above calls it Not working, but Colin would call it Waiting on feedback. Options: a cheap check on `last_assistant_message` (ends with a question), a small model call to classify it, or let Colin flip the state by hand. Pick one with Colin.

Do not parse transcript files for state. The docs say transcripts live at `~/.claude/projects/<project>/<session-id>.jsonl`, and that the entry format is internal and changes between versions. Use hook payloads instead.

Sessions page: https://code.claude.com/docs/en/sessions.md

## 6. Spikes to run first

Do these before writing app code. Each is small and each can change the design.

1. **Log every hook event.** Install a catch-all command hook that appends the stdin JSON to a file. Run real work in the VS Code extension and in the desktop app's Code tab. Confirm the events in section 5 fire on both surfaces, and save sample payloads as fixtures. Everything else depends on this.
2. **Plain-text questions.** Collect a few `Stop` payloads where Claude asked something. Decide how to classify them.
3. **Session identity.** Confirm `session_id` is stable across resume in both surfaces, and find the best source for a task title (first prompt, `session_title`, or a generated title).
4. **Opening the right session.** The VS Code docs give a URL handler: `vscode://anthropic.claude-code/open?session=<id>&prompt=<text>`. `session` resumes a session from the folder open in VS Code, and `prompt` pre-fills the box without sending. Test it with several VS Code windows open to see which window receives it.
5. **Answering from the app.** See section 7. Test whether a hook that waits for the app's answer delays or replaces the prompt inside VS Code.
6. **Desktop app sessions.** Find out how they identify themselves in hook payloads and whether there is a way to focus one from outside.

VS Code settings page: https://code.claude.com/docs/en/vs-code-settings.md

## 7. Acting on agents

The mock shows answer buttons, replies, and launch. The docs suggest these are possible, but none has been tested. Suggested order: ship observe-only first, then add actions one at a time.

| Action in the UI | Candidate mechanism | Notes |
| --- | --- | --- |
| Open in VS Code | `open "vscode://anthropic.claude-code/open?session=<id>"` | Lowest risk. Do this first. |
| Allow or Deny a permission | A `PermissionRequest` hook returns `hookSpecificOutput.decision.behavior` of `allow` or `deny` | The hook must wait for Colin's click. Spike 5 decides whether that is acceptable. |
| Answer a question | A `PreToolUse` hook on `AskUserQuestion` returns `permissionDecision: "allow"` with `updatedInput` carrying the `answers` | The docs say allow alone is not enough, the answers must be supplied. |
| Free-text reply, Send a note | Pre-fill the VS Code prompt with the URL handler's `prompt` parameter | Colin still presses Enter in VS Code. |
| Free-text reply, Send a note (alternative) | Post to the session's inbox socket (`CLAUDE_CODE_MESSAGING_SOCKET`, exported to hooks) | Arrives as a message from another session, not from the user. It cannot approve anything and is subject to the session's inbound controls. |
| Prompt a session that is not open anywhere | `claude -p --resume <session-id> "text"` | Do not use on a session that is live in another process. The docs warn that two processes resuming one session both write to one transcript and messages can go missing. |
| Launch agent | `vscode://anthropic.claude-code/open?prompt=<text>` or `claude --bg "<task>"` | Needs Colin's decision on where launched agents run. |
| Close out | App state only | Free the desk. Do not delete transcripts. |

Cross-session messaging: https://code.claude.com/docs/en/cross-session-messaging.md
Agent view and background sessions: https://code.claude.com/docs/en/agent-view.md

## 8. Suggested architecture

Not decided. This is a starting proposal.

- **Collector.** Hooks in `~/.claude/settings.json` for the events in section 5. A command hook with `async: true` that appends each event to a local spool file is the robust base, because it works when the app is closed. Add an HTTP hook to a localhost port only for the actions that need an answer.
- **Installing hooks.** The app merges its hooks into the user's settings with consent and removes only its own on uninstall. Never overwrite existing hooks.
- **Store.** A small local store: agents (session id, desk, robot, name, task title, cwd, state, kind, timestamps, Jira keys, last seen by Colin), and an event log. Close-out and "last looked" are app state, not Claude Code state.
- **UI.** Menu bar item, popout, and main window over the same store.
- **Stack.** The design is HTML, CSS, and inline SVG with CSS animations. A web-view shell (Tauri is the lightest option on macOS) can reuse `design/robots.css` and the robot SVGs almost as they are. A native SwiftUI app is a better menu bar citizen but means redrawing and re-animating the robots. Recommendation: Tauri, unless Colin wants native.
- **Privacy.** Everything stays on the Mac. No network calls until Jira is added.

## 9. Jira (later, design for it now)

- An agent can be linked to one or more Jira tickets. The mock uses placeholder keys (APP-231, APP-240). Real keys and the linking method are undecided. Branch name, a key in the prompt, or manual linking are all options.
- A linked, not-working agent shows "Closes with <key>" and closes out automatically when every linked ticket is Done. Colin can still close it out by hand.
- Later the same surfaces show people from Jira: a person, their current ticket, and its status. Keep the agent record general enough that a human with a ticket fits the same card and the same desk.
- Time scale differs: agents change state in minutes, people in days.

## 10. Visual design

Files are in `design/`.

- `tokens.css`: colours for light and dark, and the three typefaces.
  - Red `#a3241c` means waiting on feedback. Navy `#1f3557` means working. Grey outline means not working. Colour is never the only signal: position, motion, and labels carry state too.
  - Newsreader for names, headlines, and anything in an agent's own words (italic). Inter for UI. IBM Plex Mono for labels and live action lines.
  - Square buttons and hairline rules, following the site.
- `robots/*.svg`: the six robots. `robots.css`: state colours and animations.
  - Working: an arc circles the robot, eyes scan, arms tap, chest bars bounce, small bits rise.
  - Waiting on feedback: it hops, waves one arm, flashes its antenna, and shows a "?" bubble.
  - Not working: outline only, eyes closed, a drifting "z".
  - With more than six agents, robot designs repeat. Name and desk number keep them distinct. More designs would help.
- Voice: agents speak in the first person ("I reproduced it", "so I came to ask"). Actions use people verbs (Tap on the shoulder, Close out).
- Respect `prefers-reduced-motion`. The CSS already turns the animations off.

The HTML files are static references flattened from the design canvas. They contain sample data and nothing is wired up. Build real components from them rather than shipping them.

Design canvas with every round of exploration: a private page of the owner's. Its link is in `CLAUDE.local.md`, which is kept out of the repo.

## 11. Suggested build order

1. Spikes 1 to 4. Output: a fixtures folder of real hook payloads and a short findings note.
2. Collector and store. A CLI that prints the live agent list with states is enough to prove it.
3. Popout with staff cards, read-only, plus the menu bar dots. Open in VS Code as the only action.
4. Full window office and briefing, read-only.
5. Close-out, desk assignment, and "since you last looked".
6. Actions, one at a time, in the order of section 7.
7. Jira linking and automatic close-out.

Acceptance check for step 3: with three real agents running in VS Code, the popout shows each one in the right state within a second or two of the change, and the menu bar count matches the number waiting on feedback.

## 12. Things that are easy to get wrong

- Do not assume a fixed number of agents anywhere.
- Do not let a robot's identity depend on its position in a sorted list. Desk number and name are the identity.
- `Stop` is not the same as "task complete". It only means the turn ended.
- A permission prompt and a question are both "waiting on feedback" but need different answer UI.
- Hooks also fire for subagents. Do not show subagents as their own desks unless Colin asks.
- Keep the popout fast. It is the surface he will use most.
