# Kickoff prompt

Paste this into a new Claude Code session opened in the repo where this folder lives. Adjust the path if you moved the folder.

```text
I'm building a Mac app called Ground Control (working title) to watch and steer my parallel Claude Code agents. All the context is in ./ground-control-handoff.

1. Read ./ground-control-handoff/HANDOFF.md in full.
2. Open the design references in ./ground-control-handoff/design: start with screens/office-light.png and screens/popout-light.png, then read office-light.html, popout-light.html, tokens.css and robots.css.
3. Tell me in a short summary what you understand we are building, then ask me the questions under "Open, needs Colin" in section 2. Wait for my answers.
4. Do not write app code yet. First run spike 1 from section 6: set up a catch-all hook that logs every Claude Code hook event to a file, tell me exactly what you are adding to my settings before you add it, and help me collect real payloads from the VS Code extension and the desktop app.
5. After the spikes, propose a plan that follows the build order in section 11, and check the Claude Code docs linked in the handoff again before relying on any hook detail, since they change often.

Treat the "Confirmed by Colin" list as requirements. Treat "Design defaults" as changeable, and ask before changing them.
```
