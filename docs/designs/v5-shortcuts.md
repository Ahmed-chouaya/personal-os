# v5 phase 2 follow-up: rebindable keyboard shortcuts

* **Status:** Draft; two fresh reviewers will critique it before build. Needs the author's go.
* **Why:** every shortcut is a hardcoded `if` in one global handler, the page keys live in `PAGES`,
  Work adds its own `B` listener, and the help sheet and the manual are separate hardcoded lists.
  The roadmap asks for a **shortcut registry in Settings › Shortcuts**.

## Scope

* **A registry** of named actions with default bindings, stored locally per browser.
* **Settings › Shortcuts:** capture a new binding, refuse conflicts, reset one or all; the
  single-key toggle moves here.
* **One dispatcher** replaces the ad-hoc handlers: the global handler, Work's `B`, the item keys
  and the help sheet all read the registry.
* No daemon, API or migration change. Out of scope: mouse gestures, per-page custom actions, sync
  across browsers.

## Actions and defaults

| action | default | scope |
| --- | --- | --- |
| `palette` (search and commands) | `mod+k` | global |
| `assistant` (ask the chief) | `mod+j` | global |
| `go.work`, `go.team`, `go.projects`, `go.chat` | `g w`, `g t`, `g p`, `g c` | global |
| `go.inbox` (Work, in review) | `g i` | global |
| `go.settings` | `g s` | global |
| `go.overview`, `go.jobs`, `go.opportunities` | `g v`, `g j`, `g o` | global |
| `move.down` / `move.up` | `j` / `k` | list |
| `item.accept`, `item.edit`, `item.reject` | `a`, `e`, `r` | item |
| `item.useful`, `item.not_useful` | `u`, `n` | item |
| `help` (the sheet) | `?` | global |
| `work.board` (List/Board) | `b` | Work |

`mod` is Ctrl on Linux/Windows and Command on macOS. **Arrow keys and Esc are reserved** and keep
their meaning (`move` and close/back) without being rebindable: a page needs a way out with one
hand. `?` is Shift+`/`; the registry normalises it.

## Binding grammar

A binding is one of:

* **a chord:** `mod+k`, `ctrl+shift+p`, `alt+1` — optional `mod|ctrl|meta|alt|shift`, then exactly
  one key (a letter, digit, `?`, `/`, `,`, `.`, `[`, `]`, `-`, `=` or `space`);
* **a sequence of two plain keys:** `g w`, `g t` (letters or digits only, no modifiers).

Anything else is refused with the reason. A binding is normalised (lowercase, `cmd`→`mod`,
`option`→`alt`, `esc`→`escape`) before storage and matching.

**Refused at capture:** browser-reserved chords (`mod+w`, `mod+t`, `mod+n`, `mod+q`, `mod+l`,
`mod+r`, `mod+shift+r`, `mod+s`, `mod+p`, `mod+o`, `f5`, `f11`, `f12`), a single-letter chord
without a modifier (`shift+a` is allowed), and `enter`/`tab`/`escape` as a binding (they belong to
the page). A duplicate of another action's binding (same scope or another) is refused: no action may
shadow another.

## Matching and the typing guard

* Chords fire even while typing (today Ctrl+K and Ctrl+J do); a chord must match the **exact**
  modifier set, so `ctrl+k` never fires for Ctrl+Shift+K.
* Plain keys and sequences fire only through `shortcutAllowed` (not in inputs, textareas, selects,
  contenteditable or a modal dialog) and only when **single keys are on**.
* A sequence starts on its first key, survives **1 s** (as `g` does today), and is cancelled by any
  other key or a second start. A chord cannot be the second step.
* The item actions dispatch to the selected item handler (`itemKeys`), now keyed by **action id**
  (`item.accept`…), not by letter, so a rebind cannot desynchronise the row.
* `work.board` runs only when the Work page is mounted; elsewhere it is inert (no accidental page
  change).
* `go.inbox` navigates to Work and asks the page for the inbox filter through the existing
  `nav('work')` plus a small custom event/value; the registry owns the mapping, `PAGES` loses its
  `key` field.

## Settings › Shortcuts

A sixth Settings section (after Labels):

* the single-key toggle (moved from General; the same `pos.singleKeys` value, so an existing choice
  survives);
* a table: action name, a short description, the current binding drawn as keys (`⌘ K`, `G then W`),
  **Change** and **Reset**;
* **Change** captures the next chord or two-key sequence in place, validates it and shows the
  conflict or malformed reason; Esc cancels the capture (and does nothing else while capturing);
* **Reset all** restores every default, with a confirm;
* a note that arrow keys and Esc are fixed.

## Storage

`localStorage["pos.shortcuts"]` holds `{version: 1, bindings: {action: "binding"}}`, merged over the
defaults on load. Unknown actions, malformed bindings and known browser-reserved chords fall back to
the default (a corrupted value never leaves a dead key). Saving writes the whole map. The in-app
`?` sheet renders from the merged registry, grouped by scope, so the sheet always matches what the
keys do; the manual documents the defaults and points at Settings › Shortcuts (it is compiled into
the chat prompt, so it keeps the static defaults).

## Failure modes

| Case | Behaviour |
| --- | --- |
| duplicate binding | refused at capture, naming the action that holds it |
| browser-reserved chord | refused with the reason |
| malformed or too long | refused; nothing saved |
| Esc during capture | capture cancelled, no action |
| stored JSON corrupt | defaults used; the bad key is ignored |
| single keys off | plain bindings and sequences inert; chords still work |
| typing in a field | plain bindings inert; chords work |

## Tests

**`npm run e2e`** (the dashboard has no unit runner; the matcher is pure but exercised here)
* Settings › Shortcuts: rebind `go.team` to `g x`; press `g x` and land on Team; the `?` sheet shows
  `G then X`.
* Try `mod+k` for `go.team`: the conflict is refused and names the search action.
* Try `mod+w`: refused as reserved. Try `g` alone: refused as incomplete.
* Reset all: `g t` works again.
* Rebind `work.board` to `x`, go to Work, press `x`: the board toggles; the same key on Team does
  nothing.
* Turn single keys off: `g x` and `x` do nothing; `mod+k` still opens the palette. Turn it back on.
* Typing in the Work search box: `b` inserts the letter, never toggles the board.

**`cargo test`** — none: no Rust change. (The suite still runs to prove the daemon untouched.)

## Security notes

* Bindings are local UI preferences; nothing is sent to the daemon and no action gains a permission
  it did not have. A rebind can only trigger the same command the default did.
* Capture ignores IME composition (`isComposing`), never evaluates a binding as code, and stores
  only the grammar above.
* The typing guard and the dialog guard still apply, so a shortcut cannot fire while the author is
  writing or while a destructive confirmation is open.
* No migration; a corrupt local value degrades to defaults.

## Out of scope

Mouse or touch bindings, per-page action lists, importing/exporting bindings, syncing across
browsers, rebinding arrows/Esc/Enter/Tab, and a daemon-side shortcut table.
