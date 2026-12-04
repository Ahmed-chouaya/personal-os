# Personal OS v3: dashboard UI

* **Author:** Ahmed Chouaya
* **Date:** 2026-11-30
* **Status:** Built 2026-11-30 (dashboard rebuilt, §8 endpoints added, e2e suite in `dashboard/tests`). Earlier: draft, reviewed (design review on 2026-11-30; findings folded in). Its layout direction is to be chosen by the author from mockups (§9). Build only after approval.
* **Builds on:** `mvp.md`, `v1.md`, `v2-chat.md`. Research: `docs/research/ui-references.md`.

## Goal

The dashboard becomes the place where one person supervises background AI work in under two minutes a day:
* see what needs them;
* act on it with the keyboard;
* trust that everything else is recorded.

Direction (from the author): Linear's clarity, Raycast's keyboard-first desktop feel, and a mission-control view of autonomous work. Not a generic AI SaaS dashboard.

## Non-goals

* Tauri packaging (later).
* Mobile layout beyond "readable".
* Charts.
* KPI tiles.
* Themes other than dark and light.
* Changes to permissions or job logic. This is UI over the existing API, plus the small additions in §8.

## 1. Information architecture

The sidebar has 7 items. Related views are tabs inside a page, never extra sidebar items.

| Item | Tabs | Replaces |
|---|---|---|
| **Home** | — | Overview |
| **Inbox** | To review · Posts · History | Inbox, Posts |
| **Chat** | (thread list) | Chat |
| **Jobs** | Queue · History · Schedules | Jobs |
| **Timeline** | — | the events list on Overview |
| **Opportunities** | — | Opportunities |
| **Settings** | General · Accounts · Permissions · Goals & memory | Settings, Goals |

**Footer of the sidebar:** one status line, for example "● daemon · weekly usage 62% · next: brief 08:00". It turns amber or red only when something is wrong: daemon unreachable, gate paused, rate limited.

## 2. Home: "Needs you"

1. **Away line:** "Since you were here: 4 jobs ran, 1 failed, 2 waiting." "Since" is the last time Home was opened, stored in `localStorage`.
2. **Needs-you list**, ranked in this order:
   1. pending chat proposals;
   2. posts that are `unknown` or `missed`;
   3. failed jobs (last 7 days, not dismissed);
   4. results to score.

   Each row shows a type icon, a title, one line of context, its age, and the main action button.
3. **Empty state:** one quiet line, "Nothing needs you · next: brief 08:00 · 3 jobs ran today", with an optional "Ask the chat…" input. No illustration wall.
4. **Latest brief:** collapsed by default and expandable.

## 3. Approval and review cards (Inbox and Home)

Every card states:
* **what it is** and **who made it** (department or chat);
* **what happens if approved**, as a consequence line, for example "publishes publicly to LinkedIn · cannot be undone" or "sends this query to a web researcher";
* **the permission level that triggered it** ("approval required");
* **the exact payload**: post text, creative image, research query, memory line.

**Actions depend on the kind of item. There is never one generic Approve.**

| Item | Actions |
|---|---|
| Post proposal or draft | **A** opens the Schedule form with focus inside it. Only the form's button, or Ctrl+Enter inside the form, commits (existing `validate_action`). |
| Research, creative, read or memory proposal | **A** accepts the payload exactly as shown. **E** opens an editor; the edited payload is re-validated server-side and shown again before the commit. **R** rejects with an optional reason. |
| `unknown` or `missed` post | "Check platform" (opens the post URL or account), "Mark resolved", "Schedule again". The last one is a new approval through the form. Never "Approve". |
| Result to score | **U** useful / **N** not useful, with reason chips. Only these cards respond to U and N. |
| Failed job | "Open trace", "Retry" (§8), "Dismiss". |

**Safety rules for keys:**
* Focus is pinned to the item's id, not its position. When a live update reorders or removes the focused item, A/E/R/U/N do nothing until the author moves focus again.
* Key repeat (`event.repeat`) is ignored.
* After an action, focus does **not** jump to the next approvable card.
* Nothing expires into approval, and there is no auto-approve.

## 4. Jobs

* **Queue tab:** a dense table with these columns:
  * status chip, title, department;
  * last run (relative time), duration, attempts, next run;
  * an "N to review →" link.

  Staleness shows on the row: "failed 2×", "waiting for usage reset".
* **History tab:** finished runs grouped by day.
* **Schedules tab:** the `every.*` cadences, editable inline.
* **Job detail** opens as a right side panel (Esc closes), or full page with Enter:
  * a header with status, a reason banner when paused or failed (gate reason, rate limit, out of attempts), and actions (cancel, retry as new job);
  * **Trace:** the prompt sent, collapsed by default; the tool steps from `transcript.jsonl`, collapsed into summary lines such as "searched the web 4×, fetched 6 pages", expandable; then the output and artifacts (creative PNG, linked post, opportunity);
  * a footer with turns, API-equivalent cost and model.

## 5. Timeline

* Events grouped by day.
* Each line: time · verb tag (ran, finished, failed, drafted, posted, approved, rejected, paused, connected) · subject · link to proof.
* Filter chips: All · Autonomous · Approved by you · Failed. A search box.
* Agent chatter and debug events (scheduler idle reasons) hidden behind a "System" filter.

## 6. Command palette (Ctrl+K) and keyboard

* **Ctrl+K** opens the palette as a modal dialog that traps focus and returns it on close:
  * fuzzy search over pages, jobs, results, threads, settings and commands (New task, Run brief now, New chat, Connect app…);
  * results grouped by type, each with its shortcut.
* **Tab switches the palette's mode** from search to "Ask chat". Enter then sends the message, so nothing is sent on Tab alone, which matters because chat spends quota. Inside "Ask chat", Tab and Shift+Tab move focus normally.
* **On a focused item, Ctrl+K** opens that item's actions.

| Key | Action |
|---|---|
| G then H / I / C / J / T / O / S | Go to a page. The sequence times out after 1 s; if it does, the second key is ignored, not treated as a single key. |
| ↑ / ↓ (also J / K) | Move focus in lists. Only after G's timeout has passed, or when no sequence is pending. |
| Enter | Open |
| Esc | Close panel → clear search → back. Asks before discarding unsaved input (reject reason, edits, settings). |
| A / E / R | Item actions (§3) |
| U / N | Score; result cards only |
| ? | Shortcut sheet |

New task and New chat are palette commands, not single keys.

**Single-key shortcuts never fire:**
* when any modifier (Ctrl, Alt, Meta) is held, apart from the defined Ctrl+K and Ctrl+Enter;
* in an input, textarea, select or contenteditable;
* while a dialog or menu is open.

A setting turns all single-key shortcuts off (WCAG 2.1.4).

## 7. Visual system

**Decision (author, 2026-11-30): use Linear's colour palette.**

The third pass applies it to all eight screens, using one shell. Mockups are in the session scratchpad (`mockups/gen3.py`, PNGs in `mockups/png/`).

| Token | Value |
|---|---|
| Canvas | #0F1011 |
| Panel | #151618 |
| Raised | #1C1D20 |
| Hover | #212225 |
| Hairline | #26272B / #2E3034 |
| Text | #EEEFF1 |
| Secondary | #B4B7BD |
| Muted | #8A8F98 |
| Faint | #62666D |
| Accent (indigo) | #5E6AD2 / #7A84E0 |
| Done | #4CB782 |
| Needs you | #F0BF4C |
| Failed | #EB5757 |
| Ready to read | #4EA7FC |

* **Type (author, 2026-11-30): Big Shoulders** (variable, weights 100 to 900, optical size 10 to 72) for the whole interface. It replaces Inter.
  * **Base text:** 15px/21px, weight 500, letter-spacing +0.012em. The optical-size axis picks the text cut at small sizes.
  * **Names, titles, group headers:** row titles 16px/650, group headers weight 700, nav 16px/600.
  * **Display:** page titles 22px/800; the detail-panel question 27px/800 with balanced wrapping; the figures in the "since you were here" strip 34px/800; creatives 900.
  * **Long reading** (briefs, research, drafts) stays in **Newsreader**, because paragraphs in a condensed face tire the eyes.
  * Both fonts are bundled locally in the app (OFL licence).
  * Mockups: `mockups/gen4.py`, PNGs in `mockups/png/v4-*`.
* **Kept from the second pass:**
  * Needs-you items written as questions;
  * status as a margin mark;
  * sentence-case headings that say what to do;
  * buttons named for what they do ("Schedule post", "Not this one", "Run again");
  * no ALL-CAPS labels, dot-joined fragments, arrows or monospace labels.
* **Craft:** 8px grid. Rows are 30px for nav, 44px in tables and 56px in lists. 16px line icons with a 1.5 stroke. Panels: a 400px right side panel for detail and traces; lists 400px wide in two-pane pages; chat column 680px.

**Superseded by the decision above:** the second pass, kept for history.
* **The idea:** a chief of staff's desk. Items in Needs you are written as questions you answer ("Publish this to LinkedIn at 09:30?"). State is shown by a coloured mark in the left margin, not dots or pills.
* **Type:** Schibsted Grotesk for the interface. Newsreader (a serif) for anything the system writes to you: briefs, research, drafts, and the found-bug summary in a trace. Both are bundled locally.
* **Copy:** sentence-case group headings that say what to do ("Waiting for your decision", "Something went wrong", "Ready to read"); real sentences instead of dot-joined fragments; no arrows on links; no ALL-CAPS labels; no greeting.
* **Palettes** (the author picks one; each is a set of variables, so switching is cheap). Columns are canvas, surface, ink, action, needs you, done, failed:

| Name | Mode | Canvas | Surface | Ink | Action | Needs you | Done | Failed |
|---|---|---|---|---|---|---|---|---|
| Night dispatch | dark | #0F1626 | #16203A | #E7EAF2 | #8FB4FF | #F2A93B | #5CC28F | #F0605D |
| Sidi Bou Said | light | #F4F6F9 | #FFFFFF | #14213D | #1B4FA0 | #C2185B | #3E7D3A | #B23A2E |
| Ledger | light | #EDF1EA | #F8FAF5 | #1E2A22 | #1F6B4A | #B7791F | #2F7D4F | #A8322D |
| Graphite & verdigris | dark | #161A1B | #1E2324 | #E4E9E8 | #4FB3A5 | #E0A33A | #7CC47F | #E06C5E |
| Swiss ink | light | #FFFFFF | #FFFFFF | #000000 | #2D3BE8 | #C25E00 | #1E7F45 | #C4262E |

The bullets below were written before this second pass. Where they disagree with it (Inter, a monospace stack for metadata), the second pass wins.

* **Type:** Inter (bundled locally, no CDN), falling back to the system UI font. Text is 13px, titles 15 to 20px, metadata in the monospace stack.
* **Colour:** near-black greys in 4 steps (canvas < card < raised < hover). Hairline borders, no shadows except on the palette and menus.
* **Colour carries meaning only:**
  * green: running or done;
  * amber: needs attention;
  * red: failed;
  * one accent for primary actions and focus.

  No gradients, glows, orbs or sparkle icons.
* **Density:** 28px nav rows, 36 to 40px list rows, a 4px spacing grid.
* **Motion:** 120 to 160ms fades and slides for panels and the palette, removed when the system asks for reduced motion.
* **Light theme:** the same tokens inverted, following the OS setting.
* **Accessibility:**
  * a visible focus ring;
  * every action reachable by keyboard;
  * colour never the only signal (status chips have text);
  * contrast WCAG AA.

## 7b. States and rendering

**States**
* **Loading** looks different from empty: a skeleton row, never "Nothing needs you".
* Home shows its empty state only when **every** source fetch succeeded.
* **Daemon unreachable:**
  * a top banner names the problem ("daemon unreachable since 14:02");
  * data stays visible but is marked "as of 14:02";
  * every action and key that changes something is disabled.
* **A section's fetch fails:** an inline error with Retry in that section.
* **The footer status line** always says what is wrong in words: paused (gate reason), rate limited until …, offline.
* **"Since you were here"** uses `GET /api/events?since=<ts>`, returning counts. It shows "200+" if capped.

**Rendering untrusted content** (carries over v2's rules)
* All agent, transcript, email and event strings render as text, or through the existing safe markdown with the right `kind`.
* URLs inside private-context output and inside trace steps are plain text.
* Search highlighting uses text nodes, never `innerHTML`.
* The only images shown come from `/creatives/{id}.png`.
* The consequence line and permission level on cards come from a fixed map keyed on proposal or action kind, never from agent text.

**Accessibility**
* Lists use a roving tabindex.
* The side panel returns focus to its row when closed.
* An `aria-live` region announces when the needs-you count changes and when an action fails.
* Pages have URLs (hash routing), so Back and the palette's jumps use real history.

## 8. API additions (small)

* **`POST /api/proposals/{id}/dismiss`** gains an optional `{reason}`. It is stored, and shown in the thread history so the chat learns from it.
* **`POST /api/jobs/{id}/retry`** creates a fresh job that copies kind, topic, prompt, `source` and `thread_id`, under the same gate rules.
  * A retried background job counts against the daily budget.
  * Allowed only for failed or cancelled `task`, `creative` and scheduled kinds. Not for `chat` or `read`.
  * A research task that came from a chat proposal is not retried directly. A new proposal card is created, so the outbound query gets a fresh click.
* **`POST /api/proposals/{id}/accept`** takes an optional `{payload}` for edits (research, creative, memory). It re-runs the strict proposal schema and caps, and stores the payload the author actually approved.
* **`GET /api/proposals?state=pending`** lists pending proposals across threads, for Home.
* **`POST /api/jobs/{id}/dismiss`** with a `dismissed_at` column: hides a failed job from Home.
* **`GET /api/events?since=<ts>`** returns counts by kind, for the "since you were here" line.
* **Job trace:** `GET /api/jobs/{id}` adds a `steps` field: a summary parsed from `transcript.jsonl` (tool name and a short input for each tool use), capped at 200.
* **Home ranking** lives in one function on the frontend and is unit-tested.

## 9. Layout direction (author chooses one)

Three mockups (static HTML, in the scratchpad), all following §1 to §7:
* **A. Linear shell:** sidebar, a Needs-you list in the main card, the detail panel on the right.
* **B. Command-first:** minimal chrome; Home is a centred stack opened from Ctrl+K and the needs-you items, with the sidebar collapsed to icons.
* **C. Mission control:** three columns side by side: needs-you queue, today's timeline, and a live trace of the job selected.

## 10. Tests

* Sorting and ranking of Home's needs-you list.
* Parsing the transcript into steps, with the cap applied.
* Retry allowed only for failed or cancelled jobs.
* Reject reason stored. An edited payload is re-validated.
* Keyboard handler: ignores inputs, dialogs, modifier keys and key repeat; focus stays pinned to the item's id when the list reorders; G-sequence timeout.
* Retry rules for each kind.
* Home empty state shows only when every fetch succeeded.
* A manual pass with the keyboard only, in both themes.
