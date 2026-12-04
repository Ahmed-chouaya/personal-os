# v5 phase 2 follow-up: rebindable keyboard shortcuts

* **Status:** Built 2026-12-04. Integration and security reviews resolved. `cargo test` 96, `npm
  run e2e` 28.
* **Why:** every shortcut is a hardcoded `if` in one global handler, the page keys live in `PAGES`,
  Work adds its own `B` listener, and eight places render key hints by hand. The roadmap asks for a
  **shortcut registry in Settings › Shortcuts**.

## Scope

* **`dashboard/src/shortcuts.ts`**: `ACTIONS` (id, label, description, scope, whether it fires
  while typing), `DEFAULTS`, `parse`/`normalise`/`match`, and a small store (`useSyncExternalStore`)
  read by the dispatcher, the sheet, the Settings table and every hint.
* **Settings › Shortcuts:** a modal capture, conflict/reserved/malformed refusals, reset one/all;
  the single-key toggle moves here and is immediate.
* **One dispatcher** replaces the global handler, Work's `B`, and the item-letter map; page actions
  register like item handlers.
* No daemon, API or migration change. Out of scope: mouse bindings, per-page action lists, sync.

## Actions, scopes and defaults

| id | label | description (the sheet shows this) | default | scope | chords |
| --- | --- | --- | --- | --- | --- |
| `palette` | Search and commands | Search pages, jobs, chats and commands; Tab switches to asking the chat | `mod+k` | global, typing | yes |
| `assistant` | Ask the chief | Ask your chief of staff from anywhere (the panel box, else the palette in Ask mode) | `mod+j` | global, typing | yes |
| `go.work` | Work | Go to Work | `g w` | global | yes |
| `go.team` | Team | Go to Team | `g t` | global | yes |
| `go.projects` | Projects | Go to Projects | `g p` | global | yes |
| `go.chat` | Chat | Go to Chat | `g c` | global | yes |
| `go.review` | Work, in review | Go to Work, filtered to issues in review | `g i` | global | yes |
| `go.settings` | Settings | Go to Settings | `g s` | global | yes |
| `go.overview` | Overview | Go to the Overview (Help › System) | `g v` | global | yes |
| `go.jobs` | Jobs | Go to Jobs (Help › System) | `g j` | global | yes |
| `go.opportunities` | Opportunities | Go to Opportunities (Help › System) | `g o` | global | yes |
| `move.down` / `move.up` | Move down / up | Move through a list | `j` / `k` | list | no |
| `item.accept` | Accept | Accept the selected item, or open its schedule form | `a` | item | no |
| `item.edit` | Edit | Edit before accepting | `e` | item | no |
| `item.reject` | Reject | Reject, with an optional reason | `r` | item | no |
| `item.useful` / `item.not_useful` | Useful / Not useful | Mark a result useful or not useful | `u` / `n` | item | no |
| `help` | Keyboard shortcuts | Show every shortcut | `?` | global | yes (the literal `?`) |
| `work.board` | List and board | On Work: switch between the list and the board | `b` | work | no |

`mod` is Ctrl on Linux/Windows and Command on macOS. `g h` is **removed** (it was an undocumented
alias for Work); `go.review` is the one way. There is no `go.*` for Help, the research Inbox,
Timeline or Home: those stay reachable from the rail and Help. The palette's Pages group is
unchanged (no key hints there).

**Only `palette` and `assistant` may use a chord that fires while typing.** Every other action —
including global navigation and `help` — respects the typing and dialog guards. `item`, `list` and
`work` actions may not take a chord at all: they approve, reject, score, start a run or write
memory, and a chord would fire while a rejection note is being typed or under the palette. Scopes
are otherwise presentation groups; the two that change behaviour are `item` (needs a selected item)
and `work` (inert off Work).

## Binding grammar

Three forms:

* **A single plain key** — `x`, `,`, `?`. Fires only through the guards; a letter is fine.
* **A sequence of two plain keys** — `g w`, `g 1`. Letters or digits; no modifiers, no `space`.
* **A chord** — `mod+<letter>`, global actions only. One modifier (`mod` only), one letter.
  `?` is the only punctuation binding and is stored as `?`.

Refused: `shift+…` (except the literal `?`), any `alt+…`, any other modifier combination
(`ctrl+shift+a`, `mod+1..4` — the model picker owns those), `space` (it activates the focused
control, including Delete and Try again), `enter`/`tab`/`escape`, `f5`/`f11`/`f12`, the
browser-reserved `mod+w/t/n/q/l/r/s/p/o`, a plain key equal to another binding's **first step**
(`g` cannot also be an action), a chord on an `item`/`list`/`work` action, and the same binding on
two actions (across scopes).

**One canonical form.** A binding normalises to `{mods: sorted set, key}`: lowercase; `cmd`/`ctrl`/
`meta` on the primary platform collapse to `mod`; `?` is key `?` (so `shift+/` and `shift+?` are
refused rather than aliased); punctuation is matched on `e.key` with shift excluded from the mod
set. The same function validates at capture, on load and at match, so a conflict cannot be hidden
behind a spelling.

## Matching

* **Auto-repeat is ignored first**, for chords too (`e.repeat`).
* **`palette`/`assistant`** fire anywhere except during a capture (they must fire while typing and
  with the palette open, or they could not be used to close it).
* **Everything else** passes `shortcutAllowed`: `composedPath()[0]` and `document.activeElement`,
  `contenteditable`, `role=textbox|spinbutton`, `isComposing`/`keyCode 229`, and an open
  `role=dialog[aria-modal=true]`. No exception for page jumps.
* A chord matches the **exact** mod set. A sequence starts on its first key, survives **1 s from
  that key** (not refreshed), and a second `g` **re-arms** it. An unmatched second key is
  **swallowed** (it never falls through to a single-key action, so `g a` cannot accept a proposal).
  Esc cancels an armed sequence.
* Every **fired** binding calls `preventDefault` (so `/` does not open quick-find and a bound letter
  does not type).
* `item.*` dispatch through `itemKeys.current.map[actionId]` where the type is
  `Partial<Record<ItemAction, () => void>>`; an absent handler is inert, no fallthrough. The pin
  keeps the handler tied to the item the author selected, not to a list position.
* **Page actions register with the dispatcher**, mirroring `itemKeys`: a `pageActions` slot keyed by
  action id. Work registers `work.board` while mounted and **its own keydown listener is deleted**,
  so a rebound default cannot keep firing. `item` and `work` are the only two behaviour-bearing
  scopes.
* `go.review` navigates to **`#/work/inbox`**; Work treats `param === "inbox"` as the Inbox filter
  (the same path whether Work is already mounted or not, survives reload/back, and is cleared by
  any other navigation — no event, no pending module value).

## Settings › Shortcuts

A sixth Settings section (after Labels):

* **Single keys** toggle, moved from General (same `pos.singleKeys` value, immediate via the store;
  General gets a one-line link). The two strings that say "Settings, General" are updated.
* A table from `ACTIONS`: label, description, the current binding drawn as keys (`⌘ K`,
  `G then W`), **Change**, **Reset**.
* **Change is a modal** (`role=dialog aria-modal=true`, "Listening…"). The store sets `capturing`;
  the dispatcher returns **before** chords and before the Esc branch, and one capture-phase window
  listener calls `preventDefault` + `stopImmediatePropagation` on every keydown (Tab/Enter
  included). A chord or plain key saves on the spot; a plain first key arms a 1 s window with a
  visible "G then…" and saves on the second; **timeout accepts it as a single plain key** (legal
  now); Esc/Tab/Enter cancel and do nothing else; losing focus or changing page cancels; IME
  composition is ignored.
* **Reset** deletes that action's override. **Reset all** confirms and **lists the `item.*` bindings
  that will change** (moving accept back to `a` re-arms a key the author may have moved on purpose).
* The single-key flag gates every plain binding and sequence; **Esc and the arrow keys bypass it**
  (always available). With single keys off, `?` is also gated: the sheet is then reached from Help,
  and Settings › Shortcuts lists everything.

## Storage and shared state

* `localStorage["pos.shortcuts"]` stores **overrides only**:
  `{version: 1, bindings: {action: "binding"}}`. Defaults are never written back, so a future
  default can still reach an author who never changed that action.
* Load: an unknown version or non-object ignores the whole map. Each entry must parse and pass the
  grammar/reserved/scope rules, and duplicates are resolved in the fixed `ACTIONS` order — the
  first action keeps it, later ones fall back to their default, and if that default is taken they
  are left **unbound** and flagged in Settings. Unknown action ids are dropped. Loading never
  writes.
* One store (module value + subscribe) holds the merged map, the `singleKeys` flag and `capturing`;
  the dispatcher, sheet, table, hints and Work read it, so a change is immediate and the table can
  never show a key the dispatcher ignores.
* The in-app `?` sheet renders from the store, grouped by scope, using each action's label and
  description; when any `item.*` binding differs from its default it shows a line naming them.

## Every key hint reads the registry

Eight hand-written displays become one `hintFor(action)` / `label(binding)` helper (or are deleted):

* `SHORTCUTS` in `App.tsx` and the sheet's "Settings, General" description;
* the Help page copy ("G then W, T, P or C");
* the Home header `Kbd J/K`; the assistant header `Ctrl J`; `parts.tsx`'s `Act k=` and `Kbd`
  hints; Work's `title="Toggle board (B)"`;
* `App.tsx`'s "turned off in Settings, General" and `Settings.tsx`'s "Takes effect after a reload".

The manual keeps the **defaults** with a heading **"Defaults — yours may differ; check Settings ›
Shortcuts"** (it is compiled into the chat prompt, so the assistant must not state a key as fact),
and its How-to steps stay key-free. The e2e Help assertion that quotes this copy is updated.

## Failure modes

| Case | Behaviour |
| --- | --- |
| duplicate binding | refused at capture, naming the action that holds it |
| reserved/`space`/`shift+`/`alt+`/`mod+digit` | refused with the reason |
| chord on item/list/work | refused ("a plain key or two keys") |
| malformed | refused; nothing saved |
| Esc/Tab/Enter in capture | cancels; the app does nothing else |
| page change or blur in capture | cancels |
| stored JSON corrupt, unknown version, duplicates | whole-map validation: defaults, then unbound + flagged; never written back |
| single keys off | plain bindings and sequences inert immediately (arrows and Esc still work); chords work |
| typing or a modal dialog | everything except palette/assistant inert |
| holding a key | ignored |

## Tests

**`npm run e2e`** — each Shortcuts test clears `pos.shortcuts`/`pos.singleKeys` first and restores
them afterwards (the suite is serial on one origin and localStorage persists).

* Rebind `go.team` to `g x` (two presses, no delay): `g x` lands on Team, `g t` now does nothing,
  and the `?` sheet shows `G then X`.
* Conflicts and refusals through the capture UI: `mod+k` for `go.team` (names Search), `space`,
  `mod+1`, `ctrl+shift+a` for `item.accept` ("a plain key or two keys"), and `g` alone (refused:
  it starts `g w`). A plain key such as `q` is accepted. No real browser chord (`mod+w`) is
  pressed — the same validator that the capture UI calls rejects it, and `mod+1`/`space` exercise
  that path without the key leaving the page.
* Capture is modal: start Change, press `mod+k` and Esc — no palette opens, nothing is saved, the
  page selection behind is untouched.
* Reset all restores `g t`, and its confirm names the `item.*` bindings that change.
* Rebind `work.board` to `x`: on Work `x` toggles and `b` does nothing; `x` on Team does nothing.
* Rebind `item.useful` to `y`: score a result (the item must be explicitly picked), then `u` no
  longer scores while `y` does.
* Single keys off **on Work**: `x` and `b` insert nothing and act on nothing immediately; arrows
  still move; `mod+k` still opens the palette; turn it back on and `x` toggles again.
* Typing in the Work search box: `b`/`x` insert letters. With a rejection note focused, a plain
  `n` does nothing.
* `g i` lands on `#/work/inbox` with Inbox selected, both from another page and while already on
  Work.

**`cargo test`** — no Rust change; the suite still runs to prove the daemon untouched.

## Security notes

* A rebind triggers the **same handler** as the default, and the number of deliberate acts does not
  shrink: item/list/work actions cannot take chords, so they never fire while typing or under a
  dialog; Space/Enter/Tab/Esc are not bindable; auto-repeat is ignored.
* Capture is modal, the dispatcher is suspended first, and a capture-phase listener stops the event
  reaching the app. A shortcut cannot be used to edit the shortcuts.
* The whole stored map is validated and deduplicated on load with the capture rules; override-only
  storage can never freeze a default. The renderer parses `{mods,key}` into `Kbd` children, uses the
  action **id** as the React key, and never treats a binding as HTML, a selector or an id.
* Palette/assistant are the only typing-time chords, which is their documented purpose; everything
  else is inert in a field or a dialog.
* No migration and nothing sent to the daemon.

## Out of scope

Mouse/touch bindings, per-page action lists, import/export, cross-browser sync, rebinding arrows/
Esc/Enter/Tab/Space, a daemon-side shortcut table, and a unit-test runner for the dashboard (the
matcher is pure but exercised through the e2e UI; it is kept small on purpose).
