# Decisions

Decisions made by the owner. Newest first. Each one is a requirement until a later entry replaces it.

## 2026-12-13, after first use

**The name is Agent Control.** It replaces the working title Ground Control everywhere a person sees it.

**A title names the overall work.** Each agent's title is a summary of what it is working on as a whole, such as "Checkout page UX improvement", so that switching between agents brings the context back at once. It is not the latest step and not the kind of document being produced. Under the title, a card shows a very short latest update. Opening an agent shows its latest steps as they stream in.

**Menu bar dots are grouped by state.** Active agents sit together on the right, with finished ones to their left. This replaces the handoff's rule of one dot per desk in desk order.

**No open desks.** Only desks with an agent are drawn. A desk appears when an agent first works and goes when it leaves.

## 2026-12-13

**Jira credentials.** The Jira stage may reuse the Atlassian email and API token already kept in the owner's Claude Code settings. Agent Control only reads from Jira.

**Approved to build.** Work through the plan's stages and check in only when something is needed.

**When an agent leaves its desk.** An agent leaves when its Claude Code session closes, or when it is closed out by hand. Jira never closes an agent. This replaces the handoff's rule that a Jira-linked agent closes itself when its tickets are Done. The owner found that open sessions in the Claude desktop app were missing from the office. Built and not yet confirmed: a session that ends and then starts again under the same id has not left. This is what every session does when the Claude desktop app restarts or a VS Code window reloads. The agent comes back to a desk as it was, so a result still waits for review and a dormant agent stays dormant. A turn that was running when the session ended is shown as stopped early. An agent closed out by hand stays closed until it works again.

**No two agents share a name.** An agent that left and comes back keeps its name and robot, unless an agent on the floor took the name while it was away. Then it gets the first free name, and the robot that goes with it. Its title and tickets stay, so it is still the same piece of work.

**Reviewed and Close out share a place.** Marking a result reviewed puts Close out where the Reviewed button was, so two clicks in a row review an agent and close it out. The owner uses it that way on purpose. Leave it.

**Jira tickets.** Most agents are tied to one Jira ticket, and some to several. When every ticket linked to an agent is Done, the agent shows a tickets-done mark. One ticket closing must not change anything on its own.

**Recurring tasks.** The app must show recurring work, such as producing invoices and drafting their emails each month, or the monthly stakeholder update. How those tasks run and what they connect to is not decided yet; the interface has to leave room for it. Proposed and not yet confirmed: a calendar on the office wall, and recurring agents that draft but never send.

**First daily-use version: watch and jump.** It shows every agent and its state, opens the right session in VS Code with one click, and can close an agent out. Answering from the app comes later, one action at a time.

**Launch runs agents in VS Code.** Launch opens the project in VS Code with the task typed in. Background sessions are not the default.

**A small model from the start.** Claude Haiku writes short titles, digests and result lines, and helps spot a turn that ended on a question. State never waits on it, and it can be switched off.

**Only sessions that work get a desk.** A session takes a desk the first time it does something while the app is running. Open but idle sessions stay in a back room.

**Projects.** It must be easy to tell which project, meaning which repository, each agent works in, and several agents can work in one repository at once. Built and not yet confirmed: agents are grouped under a tab per project, each project wears its own colour everywhere, a worktree or subfolder counts as its repository, and the owner can rename a project. Red stays reserved for waiting.

**A project's colour is the owner's to pick.** The colours are named and look the same in light and dark: light green, gold, light purple, teal, pink, olive, dark purple and the theme blue. The owner asked for the theme blue as a project colour, so navy is no longer kept for working alone. A colour the owner picks for a project stays with it for good, including while it has no agents, and is not handed to a new project. A project that was wearing it swaps.

**Finished work waits for review.** The owner asked for a difference between an agent whose result still needs a look and one that is simply parked. Built and not yet confirmed: when an agent finishes, it is "to review" until the owner marks it reviewed. Then it is dormant at its desk, possibly for days, until it is given more work or closed out. Every new result starts unreviewed. Only the owner marks a result reviewed; opening the session does not. Review is shown in plain ink in the windows, so red still means an agent is blocked on an answer. In the menu bar it is a dot half filled with the working blue; the owner found a white half too hard to see. "Not working" from the handoff now covers both forms.

**The agent panel can be hidden.** The owner asked to be able to close the panel on the right of the full window, to see the desks without any one agent's activity. Built and not yet confirmed: a "Hide panel" button at the top of the panel hides it and the office takes the full width. Nobody is selected while it is hidden, so no agent is counted as looked at. Picking a desk, someone at the door or a result in the review pile brings the panel back with that agent, and so does "Show agent panel" above the desks. The window remembers the choice the next time it opens.

**A working desk is lit.** The owner found that a moving robot and a lit screen were not enough to tell working desks from the rest. Built and not yet confirmed: in the full window, the desk of a working agent has a lit background and a glow in the working blue. Every other desk stays plain, whether its agent is at the door, has work to review or is dormant.

**Public project, personal setup.** The owner wants the app to work fully on their own Mac, and wants the repo to stay public so that a friend can copy it and set it up on their Mac the same way. No personal information of the owner's may reach the repo. Everything personal therefore lives on the person's Mac (`~/.ground-control`, `CLAUDE.local.md`, the git identity), and the repo holds only what is the same for everyone. Setup is scripted (`scripts/install.sh`, `scripts/install-hook.py`), and `scripts/check-private.sh` refuses commits and pushes that carry personal details. `CLAUDE.md` has the working rules.

**Automations report, and the app shows them.** The owner asked for work that already runs by itself on a schedule to appear with the recurring tasks, with a number for how many of its results wait for review. The number goes down as the owner deals with each one. Built and not yet confirmed: an automation writes one small report file, and the app shows it as a card on the calendar wall with the number, and as a line in the popout while the number is above zero. The menu bar stays dots only. The app never starts or stops an automation and never looks inside what it works on; counting is the automation's own job. A card says so when its automation has stopped reporting.

## From the handoff, confirmed earlier

- Three states: Working, Waiting on feedback, Not working.
- The full window is an office. The menu bar popout uses staff cards and is the most used surface.
- Agents are small robot characters, each different, with clearly different animations for working and waiting.
- The number of agents is dynamic. It must be easy to tell which task is which.
- Palette and type follow colinraby.com, in light and dark.
- It works on one laptop screen, from popout to partial window to full screen.
- Later, the same app shows what each person in the company is working on, from Jira.

## Assumed, not yet confirmed by the owner

- Tauri for the app shell (web interface in a native Mac shell), not native Swift.
- Finished agents sleep at their own desk. There is no separate review area.
- Past eight agents the desk grid adds rows. The menu bar shows up to twelve dots, then counts.
- No notification banners or sounds by default.
