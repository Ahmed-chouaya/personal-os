# UI reference research

**Design direction (author, 2026-11-30):** combine Linear's clarity, Raycast's desktop experience, and an AI mission-control dashboard's visibility into autonomous work. Avoid copying a generic AI SaaS dashboard.

**Reference list (author):**

| Role | References |
|---|---|
| Main references | Linear (UI quality, information architecture); Raycast (desktop, command-driven) |
| Mission control | Squad Mission Control; ant3869/mission-control; Skigim/mission-control |
| Agent observability | OhShot (traces, inputs and outputs); OpenHands (agent execution view) |
| Timeline and context | Rewind |
| Screens to manage agents | manoj-kumar2277/ai-agent-ui-templates (Orbit) |
| Visual concepts | AetherOps (Dribbble); Flow/Baton; Dribbble searches for AI agent dashboards and command centers |
| Pattern libraries | Mobbin (paywalled); Refero; Awwwards; Dribbble; Behance; Figma Community |

Design research for the Personal OS dashboard. This covers behaviour and patterns only: no code, assets or exact designs are taken from these products. Each finding says where it comes from.

## Raycast: desktop interaction

**Source:** the public manual (manual.raycast.com) and developer docs (developers.raycast.com), read 2026-11-30. These are documented rules, not observed motion; Raycast does not run on Linux.

**Opening and closing**
- **Hotkey:** one global hotkey toggles the window.
- **Focus:** the search field has focus on open, so typing starts at once.
- **Compact mode:** shows only the search bar until the user types.
- **Esc:** clears the text first; when the field is already empty, it goes back or closes.
- **After inactivity:** the window returns to root search.

**Root search**
- Matching is fuzzy, with three sensitivity levels.
- Ranking, highest first: exact alias, alias prefix, title fuzzy score, subtitle and keywords, frecency (frequency plus recency).
- Picks are learned per query.
- Aliases match by strict prefix. An alias followed by a space jumps to the first argument.
- Favorites are pinned above other results when the query is empty.
- The empty query shows recent items, today's events and favorites.
- ↑ at the top of the list cycles through search history.
- The placeholder says what can be searched in the current context.

**Navigation**
- Views form a stack. Esc pops one level.
- Backspace in an empty field goes back.
- A dedicated shortcut pops all the way to root.

**Actions**
- Enter runs the primary action (the first in the list). Cmd+Enter runs the secondary action; Alt+Enter the third.
- Cmd+K opens the Action Panel for the selected item: a titled panel with grouped sections, each action showing its shortcut on the right, its own fuzzy search, and destructive actions in red.
- Sub-menus replace the panel; Esc returns.

**Feedback**
- A Toast reports expected errors.
- A thin loading bar sits under the search bar. Render first, fill in later.
- A custom empty view has a title, an icon, a description and actions.
- On error, keep showing cached data rather than a blank screen.

**Content types**
- **List:** sections, plus an optional detail pane on the right.
- **Detail:** markdown plus a metadata side panel.
- **Form:** Cmd+Enter submits, Tab moves between fields, validation runs on blur.
- **Grid:** a list with room for images.

## Linear: application feel

**Source:** the logged-in Linear app, observed 2026-11-30 through a Chrome DevTools session in a fresh profile the author logged into. Screenshots are in the session scratchpad. The homepage capture is Evidence `ev_b382b346…`.

**Onboarding (5 steps, dots at the bottom)**
- **Layout:** two halves. The form sits on the left, a blurred animated product scene on the right.
- **Each step:** one question with one primary button and a quiet "Skip". Steps cross-fade (the whole panel fades out, then in) while the active dot widens into a pill.
- **The steps:** profile → invite team → connect GitHub → connect Slack → updates. Nothing is forced; every step can be skipped.
- **The final step** uses toggles for preferences and ends with "Finish", not "Next".

**Shell**
- **Sidebar:**
  - **Personal views:** Inbox (with a count), My issues, Reviews (dot), Documents, Agent.
  - **Workspace:** Projects, Views, Loops, More.
  - **Your teams:** a collapsible tree.
  - **Try:** a short list of setup steps.

  Nav rows are 28px tall. Section headers are muted and collapsible (▾).
- **Main panel:** an inset rounded card on a slightly darker canvas.
- **Header:** a breadcrumb (Team › Issues), a star, then an actions area on the right.
- **Footer bar:** a persistent "Agent" button and a history icon at the bottom right.

**Lists**
- Grouped by status, with a group header showing a count and a + button.
- Rows are 44px: id (muted), status icon, title, then assignee and date on the right.
- Tabs above the list for saved filters (Active / Backlog / All issues), with filter, display and side-panel toggles on the right.

**Item view**
- The header shows the id, title, star and ⋯ menu.
- The content column is centred and readable, with a large title.
- A **right properties panel** holds Status, Priority, Assign, Labels and Project. Empty values show as muted "Set priority" / "Add label" affordances, so there are no empty fields, only invitations to act.

**Inbox**
- Two panes: notification list (unread dot, title, one-line preview, relative time) and a detail pane.
- An empty state with an illustration and "1 unread notification".

**Command menu (Ctrl+K)**
- Opens centred over the content. The input says "Type a command or search…".
- **"Ask Linear · Tab" sits on the right of the input:** Tab switches the same box from commands to the AI assistant.
- Results are grouped by object type (Issues, Projects, Documents, Views). Each action shows its shortcut: single keys (`C` create, `V` fullscreen) or sequences (`N then P` new project).

**Agent page**
- Chat-first: "New chat ▾" switches threads.
- An empty state with a large centred "Ask Linear…" composer (+ for attachments, round send button).
- Under it, a dismissible row of example task cards (Create a project / Research a topic / Set up a team).

**Visual system (measured)**
- **Font:** Inter Variable, falling back to the system font.
- **Colour:** text near white in LCH; surfaces are near-black greys in steps (canvas darker than the panel card). One accent colour (indigo) used sparingly: the send button, unread dots, toggles.
- **Borders:** hairlines instead of shadows; rounded corners of about 8 to 10px.

## Agent-operations products

Sources, 2026-11-30: the Squad article, the AetherOps Dribbble concept, Flow.

**Squad**

Only its "Today" sidebar (Tasks, Needs you, Docs, Inboxes, Routines) was seen; everything else comes from its docs.
- Opens on the queue, not on charts, with the "Needs you" count in the tab title.
- A board with "Needs you" as its own column.
- A "stuck N days" badge on a card when it hasn't moved.
- Run history by day: trigger, model, tokens, stop button.
- Every "done" links to the artifact that changed, not the agent's own summary.
- Agent-to-agent chatter collapsed into a structured log.
- Debug and heartbeat views kept out of the main nav.

**AetherOps (mockup, seen)**
- An approval queue with a count badge. Each row: type icon, title, one-line context, status pill.
- Alerts that say what changed, each with one "Review" action.
- A cost chart. Its KPI tiles and glowing routing map are the anti-pattern.

**Flow:** it's a blockchain product, not the intended agent tool. Its status cards with "updated just now" still transfer.

**Not reachable:** OhShot and Rewind block automated browsers with Cloudflare. Rewind has also been shut down (Meta bought its maker, Limitless, in December 2025). From Rewind reviews (claimed, not seen): a scrubbable, searchable timeline of your own history; you can ask questions about it; it lives quietly in the menu bar. The main critique: the timeline gives no summary, so reviewing it is a chore.

## Open-source agent dashboards

Code was read for ideas only; none is reused.

**ant3869/mission-control** (no license, all rights reserved)
- Home is a ranked "Priority queue: needs your eyes first" covering approvals, overdue items, failures and errors.
- Approval cards show the **exact payload**, rendered by type (diff, command or text).
- **Rejecting requires a reason**, which stays on the card and feeds back to the agent.
- Agent-generated ideas are triaged with like, snooze, "built it" and reject-with-reason.
- Related views are tabs inside one page, so the sidebar stays short.
- Colour is used only for meaning: green live, amber warning, red critical.
- A trace view shows a waterfall chart beside a tree of steps.

**Orbit / manoj-kumar2277** (no license)
- Each approval card says who wants it, a risk pill, the reason, a **list of consequences ("cannot be recalled once sent")**, a payload preview, A/R keyboard shortcuts, and Pending / Approved / Rejected tabs.
- **A permissions grid** of actions against agents, each cell Deny / Ask / Allow, with presets and an unsaved-changes bar. That's our autonomous / approval / restricted.

**OpenHands** (MIT)
- **Chains of tool steps collapse into one line** ("Ran 3 commands, read 2 files, made 1 edit") that expands.
- One readable view per tool, never raw JSON.
- An exact list of agent states, which drives the status chip and controls.
- Inline confirmations that can only be answered once, with keyboard shortcuts.
- **A banner explaining why something was paused automatically.**
- A live phase line shown only while running or failed.
- Suggestion cards in empty states.

**Skigim/mission-control:** GitHub returns 404 (private or deleted).

## Pattern libraries

About 36 Dribbble app screens were sampled, plus Refero's public pages. Mobbin, Figma and most of Refero are paywalled or blocked.

**Common layouts:** a left sidebar (most of them), a row of 3 to 5 KPI cards with deltas (about 22), a big chart (about 15), a "Good morning, Name" greeting (about 10), an empty "What can I do for you?" box as home (about 7), activity or trace lists (about 7), a copilot panel beside a table (about 5), approval queues (about 4).

**Real products on Refero look different from Dribbble concepts:** dense, table-first, one accent colour, honest empty states. Linear-style means near-black, fine borders, monospace metadata.

## Synthesis for Personal OS

### Patterns to adopt

1. **"Needs you" is home.** One ranked list of approvals, results to score, failed jobs and pending chat proposals, with the count in the window title. When empty, a single quiet line ("Nothing needs you · 2 jobs ran today · next: brief 08:00"), matching the stay-idle principle.
2. **A "since you were away" line** above the feed ("4 jobs ran, 1 failed, 2 waiting"), then the day-grouped timeline. Summary first, detail on demand.
3. **Approval cards spell out what will happen:**
   - the exact payload (post text plus creative preview), target account and time;
   - a consequence line ("publishes publicly · cannot be undone");
   - the permission level that triggered it;
   - Approve / Edit / Reject-with-reason, keyboard A / E / R.

   The reason is stored and fed into later prompts.
4. **Every "done" links to its proof:** the result, the post URL, the memory line. Never only the agent's summary.
5. **Jobs as a dense table:** status chip, department, last run (relative time), duration, next run, attempts, and an "N to review →" link. Staleness ("stuck 2d", "failed 2×") shows on the row.
6. **Job detail as a trace:** the prompt sent, tool steps collapsed into summary lines, output, artifacts, cost and turns, plus a banner saying why it's paused or failed (gate reason, rate limit, retry count).
7. **Activity timeline grouped by day,** with verb tags (ran, drafted, posted after approval, paused) and a filter for autonomous / approved / failed. Searchable. This is how the "every action visible" rule shows up in the UI.
8. **Usage as one status line:** "weekly usage 62% · pace 1.2× · resets Tue". No chart wall.
9. **Ctrl+K palette with Tab to chat** (Linear and Raycast): jump to any job, result or setting; run now; approve the selected card. Enter is the primary action, Ctrl+K on an item opens its actions, Esc goes back. Chat also opens as a side panel next to the item being discussed.
10. **Permissions as a grid** of actions against apps (blocked / ask / allowed), editing the Rust-enforced policy and never bypassing it.
11. **Linear-style shell:** dense sidebar (28px rows), inset main card, hairline borders, Inter, near-black greys, **colour only for meaning** (green live, amber attention, red failed, one accent for actions). Empty values read as invitations ("Add note").

### Anti-patterns (avoid)

- **KPI tiles with % deltas, gauges, donuts, sparklines that drive no decision.** These are team metrics that mean nothing to one person.
- **Neon glow, purple gradients, glowing "AI orb", sparkle ✦ badges, sci-fi HUD styling.**
- **A greeting plus an empty prompt box as the home page,** and decorative routing or flow diagrams.
- **Pretending there's a team:** agent rosters with avatars, "active agents: 18", "all systems operational" boxes. Show daemon status only when it's down.
- **Raw JSON or agent chatter in the main feed;** debug views in the main nav.
- **Auto-approve switches, or expiry timers that act on their own.** Uncalibrated "95% confidence" numbers.
- **Long sidebars with 20+ items:** use tabs inside pages.
