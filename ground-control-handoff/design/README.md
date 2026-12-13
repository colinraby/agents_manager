# Design references

Everything here is a reference, not production code. The HTML files are static, use sample data, and nothing is wired up. Open them in a browser. They load fonts from Google Fonts, so they look right only when online.

## Screens

| File | What it shows |
| --- | --- |
| `office-light.html`, `office-dark.html` | Full window: the office, with the briefing open on an agent waiting on feedback (a question) |
| `office-briefing-permission.html` | Same window, briefing on an agent waiting on feedback (a permission) |
| `office-briefing-working.html` | Briefing on a working agent |
| `office-briefing-not-working.html` | Briefing on a finished agent with no Jira ticket (manual Close out) |
| `office-briefing-jira-linked.html` | Briefing on a finished agent linked to Jira (closes itself when the ticket is Done) |
| `popout-light.html`, `popout-dark.html` | Menu bar item and popout with staff cards |
| `screens/*.png` | Screenshots of each of the above, taken with fallback fonts |

The full window is designed at 1280 by 840. The popout is 380 wide.

## Assets

| File | What it is |
| --- | --- |
| `tokens.css` | Colours for light and dark, and the type classes |
| `robots.css` | Robot state colours and animations. Read the comment at the top for how to wrap an SVG |
| `robots/otto.svg` and five more | The six robots, drawn on a 48 by 48 grid. Standalone files show the Working colours |

## Reading the markup

- A robot is `<span class="d STATE">` wrapping an inline SVG. `w` is waiting on feedback, `k` is working, `z` is not working.
- `.desk` is one desk in the office. `.seat` holds the robot, the monitor (`.mon`, with `.on` when lit), and the desk top (`.top`). `.ghost` is the empty seat of an agent that is at the door.
- `.qi` is one agent in the line at the door.
- `.m` is the small mono caps label, `.n` is Newsreader, `.mono` is the live action line.

Sample ticket keys (APP-231, APP-240), agent names, repos, and tasks are all made up.
