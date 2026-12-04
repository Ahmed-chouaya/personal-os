# DESIGN.md: Personal OS

## Product

* **What:** a local "chief of staff" workspace for one person. You give work to agents as issues. Agents run on this PC with their skills and return deliverables (posts, images, videos, research) for you to approve.
* **For:** the author, a technical founder running Sponsrs and The Influencers Lab and building a personal brand. They want work done, not reports.
* **Primary job of every screen:** show what needs you, and let you hand work to an agent in one step.
* **Tone:** a calm, dense, keyboard-first tool. Sentence case, plain verbs, no marketing copy.

## Visual direction

* **Layout and behaviour:** matched to the captured reference workspace app (captures in `~/.local/share/personal-os/reference-captures/`, kept out of the repository; the product is never named).
* **Surface style:** dark-first, after the author's two references:
  * a dark knowledge base with a rounded icon rail, a tree with count chips and a segmented control;
  * a node-flow canvas with dark cards, dashed animated edges and coloured event pills.
* **Light mode:** matched to the reference's own light theme. The theme follows the system setting until the Appearance page arrives in phase 3.

## Tokens

Values were measured from the rendered reference (OKLCH). Dark is the default.

| Token | Dark | Light |
|---|---|---|
| background | oklch(18% .005 285.8) | oklch(98.8% 0 0) |
| foreground | oklch(98.5% 0 0) | oklch(14.1% .005 285.8) |
| card | oklch(21% .006 285.9) | oklch(100% 0 0) |
| popover | oklch(23.5% .007 285.9) | oklch(100% 0 0) |
| sidebar | oklch(21% .006 285.9) | oklch(96.4% .001 286.4) |
| muted / accent | oklch(27.4% .006 286) | oklch(96.7% .001 286.4) |
| muted-foreground | oklch(70.5% .015 286.1) | oklch(50.5% .016 285.9) |
| faint-foreground | oklch(60% .015 286.1) | oklch(60.6% .016 285.9) |
| border | oklch(100% 0 0 / .06) | oklch(94.5% .003 286.3) |
| sidebar-border | oklch(100% 0 0 / .1) | oklch(92% .004 286.3) |
| primary | oklch(92% .004 286.3) | oklch(21% .006 285.9) |
| ring | oklch(55.2% .016 285.9) | oklch(70.5% .015 286.1) |
| destructive | oklch(70.4% .191 22.2) | oklch(57.7% .245 27.3) |
| radius | 0.5rem | 0.5rem |

**State colours** (from the canvas reference, used only for meaning):
* working: blue oklch(62% .19 260)
* review or waiting: violet oklch(60% .22 293)
* asking: orange oklch(72% .17 55)
* error: red (destructive)
* done: green oklch(70% .17 150)
* idle: faint-foreground

## Type

* **Family:** Inter Variable for UI and content. Geist Mono only for keys and IDs.
* **Scale:**

  | Size | Use |
  |---|---|
  | 12 | meta, counts |
  | 13 | secondary text, chips |
  | 14 | navigation, lists, body in dense views |
  | 15 | reading text in issues and chat |
  | 16 | page titles in headers |
  | 20 | issue titles |
  | 24 | empty-state heroes |

* **Weights:** 400 and 500, plus 600 for titles. Tabular figures on counts, times and costs.

## Layout

* **Shell:**
  * 56 px rail, holding 36 px icon buttons with a 10 px radius. The active one has a muted fill and a 2 px left marker.
  * 280 px section sidebar, then the main area.
  * Headers are 48 px tall with a hairline border.
* **Sidebar:**
  * Group headings at 12 px muted.
  * Rows 32 px tall, 14 px text, 8 px radius.
  * Counts in muted chips (reference 1), tree lines for nesting.
* **Board:** status columns 280 px wide, with a 12 px gap. Each column header has a status icon, the name and a count. Cards are 8 px radius on `card`, with a hairline border.
* **Issue detail:** content up to 760 px wide, centred. Properties panel 320 px.
* **Segmented controls:** inset on `muted`, with the active segment on `card` (reference 1).

## Map canvas (reference 2)

* Background `background`, with a faint dot grid.
* **Nodes:** 8 px radius cards on `card` with a hairline border, a 16 px icon and a 14 px label.
  * A working node gets a 1.5 px state-colour border and a soft glow.
  * Selected nodes get a 2 px `ring` outline (violet is reserved for the review state).
* **Edges:** 1.5 px `border`-coloured lines with rounded elbows.
  * Live runs are dashed in their state colour and animate along the path (reduced motion: static dashes).
* **Event pills:** rounded full, filled with the state colour, 12 px text with an icon (Request, Messaging, Asking, Error).
* Small caption chips under nodes (11 px uppercase allowed only here, matching the reference: GETTING REPORTS, LOADING).

## Principles

1. The reference layout wins on structure; the author's references win on surface.
2. Colour means state, never decoration.
3. Every agent action is visible: a run, a comment, a deliverable, an event.
4. Nothing goes public without a click.

## Decisions log

* 2026-12-01: dark-first; tokens measured from the reference's dark theme. Why: the author's two references are dark.
* 2026-12-01: Inter replaces Geist for UI. Why: it matches the reference workspace.
* 2026-12-01: the canvas follows reference 2. Why: the author asked for it pixel perfect.

## Open questions

* Inter font files must be bundled locally (OFL); the source is still to be chosen: npm `@fontsource-variable/inter` or the release files.
