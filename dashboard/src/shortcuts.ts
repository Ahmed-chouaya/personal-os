// v5 shortcuts: one registry of named actions, their bindings and the shared UI state
// (spec `v5-shortcuts.md`). The dashboard has no unit runner; the matcher is small and the e2e
// suite drives it through the UI.
import { useSyncExternalStore } from 'react'

export type ActionId =
  | 'palette' | 'assistant'
  | 'go.work' | 'go.team' | 'go.projects' | 'go.chat' | 'go.review' | 'go.settings'
  | 'go.overview' | 'go.jobs' | 'go.opportunities'
  | 'move.down' | 'move.up'
  | 'item.accept' | 'item.edit' | 'item.reject' | 'item.useful' | 'item.not_useful'
  | 'help' | 'work.board'

export type Scope = 'global' | 'list' | 'item' | 'work'
export type ItemAction = 'item.accept' | 'item.edit' | 'item.reject' | 'item.useful' | 'item.not_useful'

export interface Action {
  id: ActionId
  label: string
  desc: string
  def: string
  scope: Scope
  /** Only palette/assistant may fire while typing. */
  typing?: boolean
}

export const ACTIONS: Action[] = [
  { id: 'palette', label: 'Search and commands', desc: 'Search pages, jobs, chats and commands; Tab switches to asking the chat', def: 'mod+k', scope: 'global', typing: true },
  { id: 'assistant', label: 'Ask the chief', desc: 'Ask your chief of staff from anywhere (the panel box, else the palette in Ask mode)', def: 'mod+j', scope: 'global', typing: true },
  { id: 'go.work', label: 'Work', desc: 'Go to Work', def: 'g w', scope: 'global' },
  { id: 'go.team', label: 'Team', desc: 'Go to Team', def: 'g t', scope: 'global' },
  { id: 'go.projects', label: 'Projects', desc: 'Go to Projects', def: 'g p', scope: 'global' },
  { id: 'go.chat', label: 'Chat', desc: 'Go to Chat', def: 'g c', scope: 'global' },
  { id: 'go.review', label: 'Work, in review', desc: 'Go to Work, filtered to issues in review', def: 'g i', scope: 'global' },
  { id: 'go.settings', label: 'Settings', desc: 'Go to Settings', def: 'g s', scope: 'global' },
  { id: 'go.overview', label: 'Overview', desc: 'Go to the Overview (Help › System)', def: 'g v', scope: 'global' },
  { id: 'go.jobs', label: 'Jobs', desc: 'Go to Jobs (Help › System)', def: 'g j', scope: 'global' },
  { id: 'go.opportunities', label: 'Opportunities', desc: 'Go to Opportunities (Help › System)', def: 'g o', scope: 'global' },
  { id: 'move.down', label: 'Move down', desc: 'Move through a list', def: 'j', scope: 'list' },
  { id: 'move.up', label: 'Move up', desc: 'Move through a list', def: 'k', scope: 'list' },
  { id: 'item.accept', label: 'Accept', desc: 'Accept the selected item, or open its schedule form', def: 'a', scope: 'item' },
  { id: 'item.edit', label: 'Edit', desc: 'Edit before accepting', def: 'e', scope: 'item' },
  { id: 'item.reject', label: 'Reject', desc: 'Reject, with an optional reason', def: 'r', scope: 'item' },
  { id: 'item.useful', label: 'Useful', desc: 'Mark a result useful', def: 'u', scope: 'item' },
  { id: 'item.not_useful', label: 'Not useful', desc: 'Mark a result not useful', def: 'n', scope: 'item' },
  { id: 'help', label: 'Keyboard shortcuts', desc: 'Show every shortcut', def: '?', scope: 'global' },
  { id: 'work.board', label: 'List and board', desc: 'On Work: switch between the list and the board', def: 'b', scope: 'work' },
]

export const DEFAULTS: Record<ActionId, string> = Object.fromEntries(ACTIONS.map(a => [a.id, a.def])) as Record<ActionId, string>
const byId = new Map(ACTIONS.map(a => [a.id, a]))

export type Parsed =
  | { kind: 'key'; key: string }
  | { kind: 'seq'; first: string; second: string }
  | { kind: 'chord'; mod: 'mod'; key: string }

const RESERVED = new Set(['mod+w', 'mod+t', 'mod+n', 'mod+q', 'mod+l', 'mod+r', 'mod+s', 'mod+p', 'mod+o'])
const PLAIN = /^[a-z0-9?]$/
const STEP = /^[a-z0-9]$/
export const text = (p: Parsed) => (p.kind === 'chord' ? `mod+${p.key}` : p.kind === 'seq' ? `${p.first} ${p.second}` : p.key)

/** Parse a stored or captured binding. `null` means "not a binding". */
export function parse(raw: string): Parsed | null {
  const s = raw.trim().toLowerCase().replace(/\s+/g, ' ')
  if (PLAIN.test(s)) return { kind: 'key', key: s }
  const seq = s.split(' ')
  if (seq.length === 2 && STEP.test(seq[0]) && STEP.test(seq[1])) return { kind: 'seq', first: seq[0], second: seq[1] }
  const chord = s.match(/^(mod|ctrl|meta)\+([a-z])$/)
  if (chord) return { kind: 'chord', mod: 'mod', key: chord[2] }
  return null
}

/** Whether a binding is legal for an action at all (capture rules). */
export function legal(action: Action, p: Parsed): string | null {
  if (action.typing && p.kind !== 'chord') return 'this one must be a modifier chord'
  if (p.kind === 'chord') {
    if (action.scope !== 'global') return 'this one takes a plain key or two keys, not a chord'
    if (RESERVED.has(text(p))) return 'that chord belongs to the browser'
  }
  if (p.kind === 'seq' && (p.first === '?' || p.second === '?')) return 'a sequence takes letters or digits'
  if (p.kind === 'key' && p.key === '?') return null
  return null
}

/** Validate a candidate against every other action in the map. */
export function conflict(action: ActionId, candidate: string, map: Record<ActionId, string | null>): string | null {
  const a = byId.get(action)
  if (!a) return 'unknown action'
  const p = parse(candidate)
  if (!p) return 'that is not a key, two keys or a modifier chord'
  const bad = legal(a, p)
  if (bad) return bad
  const t = text(p)
  for (const other of ACTIONS) {
    if (other.id === action) continue
    const b = map[other.id]
    if (!b) continue
    if (b === t) return `${other.label} already uses it`
    const op = parse(b)
    if (!op) continue
    // A plain key may not equal a sequence's first step, and vice versa.
    if (p.kind === 'key' && op.kind === 'seq' && op.first === p.key) return `${other.label} starts a sequence with it`
    if (p.kind === 'seq' && op.kind === 'key' && op.key === p.first) return `${other.label} uses its first key`
  }
  return null
}

/** The keyboard event as a chord, a plain key, or null when it needs a second key. */
export function fromEvent(e: KeyboardEvent): Parsed | null {
  if (e.altKey) return null
  const k = e.key.toLowerCase()
  if (k === '?') return { kind: 'key', key: '?' }
  if (e.ctrlKey || e.metaKey) {
    if (e.shiftKey || !/^[a-z]$/.test(k)) return null
    return { kind: 'chord', mod: 'mod', key: k }
  }
  if (e.shiftKey) return null
  if (STEP.test(k)) return { kind: 'key', key: k }
  return null
}

// ---- the store: bindings, single keys, capture ----

interface Overrides { version: 1; bindings: Partial<Record<ActionId, string>> }

export interface ShortcutState {
  bindings: Record<ActionId, string | null>
  singleKeys: boolean
  capturing: boolean
}

const KEY = 'pos.shortcuts'
const SINGLE = 'pos.singleKeys'

function readOverrides(): Partial<Record<ActionId, string>> {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<Overrides>
    if (v.version !== 1 || typeof v.bindings !== 'object' || v.bindings === null) return {}
    return v.bindings
  } catch { return {} }
}

/** Resolve overrides over the defaults, in fixed action order, dropping invalid/duplicate values. */
function resolve(overrides: Partial<Record<ActionId, string>>): Record<ActionId, string | null> {
  const out = {} as Record<ActionId, string | null>
  const used = new Set<string>()
  for (const a of ACTIONS) {
    const candidate = typeof overrides[a.id] === 'string' ? overrides[a.id]! : a.def
    const p = parse(candidate)
    if (p && !legal(a, p) && !used.has(candidate)) {
      out[a.id] = candidate
      used.add(candidate)
      continue
    }
    const d = parse(a.def)
    if (d && !legal(a, d) && !used.has(a.def)) {
      out[a.id] = a.def
      used.add(a.def)
    } else {
      out[a.id] = null
    }
  }
  // A plain binding that equals a sequence's first step would be ambiguous on load.
  const firsts = new Set<string>()
  for (const a of ACTIONS) {
    const p = out[a.id] ? parse(out[a.id]!) : null
    if (p?.kind === 'seq') firsts.add(p.first)
  }
  for (const a of ACTIONS) {
    const p = out[a.id] ? parse(out[a.id]!) : null
    if (p?.kind === 'key' && firsts.has(p.key)) out[a.id] = null
  }
  return out
}

function initial(): ShortcutState {
  let single = true
  try { single = localStorage.getItem(SINGLE) !== 'off' } catch { /* private window */ }
  return { bindings: resolve(readOverrides()), singleKeys: single, capturing: false }
}

let state = initial()
const listeners = new Set<() => void>()
const emit = () => { for (const l of listeners) l() }
export const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l) } }
export const snapshot = () => state
export const useShortcuts = () => useSyncExternalStore(subscribe, snapshot, snapshot)

export function saveOverrides(overrides: Partial<Record<ActionId, string>>) {
  try { localStorage.setItem(KEY, JSON.stringify({ version: 1, bindings: overrides } satisfies Overrides)) } catch { /* ignore */ }
  state = { ...state, bindings: resolve(overrides) }
  emit()
}

/** Set one action's binding; returns an error for the capture UI. */
export function setBinding(id: ActionId, raw: string): string | null {
  const p = parse(raw)
  if (!p) return 'that is not a key, two keys or a modifier chord'
  const exists = byId.get(id)
  if (!exists) return 'unknown action'
  const error = conflict(id, raw, state.bindings)
  if (error) return error
  const overrides = readOverrides()
  overrides[id] = raw
  saveOverrides(overrides)
  return null
}

export function resetBinding(id: ActionId) {
  const overrides = readOverrides()
  delete overrides[id]
  saveOverrides(overrides)
}

export function resetAll() {
  try { localStorage.removeItem(KEY) } catch { /* ignore */ }
  state = { ...state, bindings: resolve({}) }
  emit()
}

export function setSingleKeys(on: boolean) {
  try { localStorage.setItem(SINGLE, on ? 'on' : 'off') } catch { /* ignore */ }
  state = { ...state, singleKeys: on }
  emit()
}

export function setCapturing(on: boolean) {
  state = { ...state, capturing: on }
  emit()
}

// ---- display ----

const isMac = /mac|iphone|ipad/i.test(typeof navigator === 'undefined' ? '' : navigator.platform || navigator.userAgent)

export function label(binding: string | null | undefined): string {
  if (!binding) return 'None'
  const p = parse(binding)
  if (!p) return binding
  if (p.kind === 'chord') return isMac ? `⌘ ${p.key.toUpperCase()}` : `Ctrl ${p.key.toUpperCase()}`
  if (p.kind === 'seq') return `${p.first.toUpperCase()} then ${p.second.toUpperCase()}`
  return p.key === '?' ? '?' : p.key.toUpperCase()
}

export function hintFor(id: ActionId): string {
  return label(state.bindings[id])
}

export function actionLabel(id: ActionId): string {
  return byId.get(id)?.label ?? id
}
