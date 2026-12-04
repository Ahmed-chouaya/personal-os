import type { Action, Autopilot, Job, Proposal } from './api'

export type NeedKind = 'proposal' | 'post' | 'failed' | 'result' | 'autopilot'
export interface Need { key: string; kind: NeedKind; group: 0 | 1 | 2; at: number; proposal?: Proposal; action?: Action; job?: Job; autopilot?: Autopilot }

export const GROUPS = ['Waiting for your decision', 'Something went wrong', 'Ready to read'] as const
const WEEK = 7 * 86400

/** One ranked list of everything waiting on the author (spec §2). Pure, so the order is testable. */
export function rankNeeds(proposals: Proposal[], actions: Action[], jobs: Job[], inbox: Job[], autopilots: Autopilot[], now: number): Need[] {
  const out: Need[] = []
  for (const p of proposals) if (p.state === 'pending') out.push({ key: `p${p.id}`, kind: 'proposal', group: 0, at: p.created_at ?? 0, proposal: p })
  for (const a of actions) if (a.state === 'unknown' || a.state === 'missed') out.push({ key: `a${a.id}`, kind: 'post', group: 1, at: a.executed_at ?? a.run_at, action: a })
  for (const j of jobs) if (j.state === 'failed' && !j.dismissed_at && (j.finished_at ?? j.created_at) >= now - WEEK) out.push({ key: `j${j.id}`, kind: 'failed', group: 1, at: j.finished_at ?? j.created_at, job: j })
  for (const j of inbox) out.push({ key: `r${j.id}`, kind: 'result', group: 2, at: j.finished_at ?? 0, job: j })
  // v5 phase 2: a paused autopilot is a problem the author must clear.
  for (const a of autopilots) if (a.enabled === 0 && a.paused_reason) out.push({ key: `ap${a.id}`, kind: 'autopilot', group: 1, at: a.updated_at, autopilot: a })
  // Group first (decisions, problems, reading), then newest first inside a group.
  return out.sort((x, y) => x.group - y.group || y.at - x.at)
}

/** Fuzzy subsequence score for the palette; 0 means no match. Consecutive and word-start hits score higher. */
export function fuzzy(query: string, text: string): number {
  const q = query.toLowerCase().trim(), t = text.toLowerCase()
  if (!q) return 1
  let score = 0, ti = 0, run = 0
  for (const ch of q) {
    if (ch === ' ') { run = 0; continue }
    const found = t.indexOf(ch, ti)
    if (found < 0) return 0
    run = found === ti ? run + 1 : 1
    score += run + (found === 0 || t[found - 1] === ' ' ? 2 : 0)
    ti = found + 1
  }
  return score
}

/** Single-key shortcuts must not fire while typing, with modifiers, on key repeat, or under a dialog (spec §6). */
/**
 * The typing and dialog guard for plain keys, sequences and navigation chords. Modifiers are not
 * rejected here: a chord's modifier set is checked by the registry. Composition is ignored.
 */
export function shortcutAllowed(e: KeyboardEvent, enabled: boolean): boolean {
  if (!enabled || e.repeat || e.isComposing || e.keyCode === 229) return false
  const isField = (x: Element | null | undefined) => {
    const el = x as HTMLElement | null
    return !!el && (el.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName) || !!el.closest?.('[contenteditable],[role=textbox],[role=spinbutton]'))
  }
  const path = typeof e.composedPath === 'function' ? e.composedPath() : []
  if (isField((path[0] as Element | undefined) ?? (e.target as Element | null))) return false
  if (isField(document.activeElement)) return false
  if (document.querySelector('[role=dialog][aria-modal=true]')) return false
  return true
}

export const PROPOSAL_COPY: Record<string, { q: (p: Proposal) => string; consequence: string; why: string }> = {
  research: { q: () => 'Send this question to a web researcher?', consequence: 'This exact text leaves your PC, together with your public profile.', why: 'Anything sent to the web needs your click' },
  read: { q: p => `Read ${String(p.payload.slug ?? 'an account')}?`, consequence: 'Reads one of your connected accounts. Nothing is changed or sent.', why: 'You allowed this read; each use still needs a click' },
  post: { q: p => `Schedule this post for ${p.payload.platform === 'x' ? 'X' : String(p.payload.platform ?? 'a platform')}?`, consequence: 'Opens the schedule form. Nothing is published until you confirm the exact text and time.', why: 'Posting always needs your approval' },
  memory: { q: () => 'Save this to memory?', consequence: 'Adds one line to memory.md. Every private job will read it.', why: 'Memory changes need your approval' },
  creative: { q: () => 'Make this image?', consequence: 'A designer with no tools draws it from this brief. Nothing leaves your PC except to Claude.', why: 'Chat steps need your click' },
  studio: { q: () => 'Make this in the studio?', consequence: 'An agent renders it on this PC in a sandbox, with your skills and voice. This brief and the attached files go to Claude; it can take a while (the Studio time limit is in Settings).', why: 'Studio jobs need your click' },
  create_issue: { q: p => `Create “${String(p.payload.title ?? 'an issue')}” for ${String(p.payload.agent_slug ?? 'an agent')}?`, consequence: 'Opens an issue and starts a run on it. The description and the files from this message go to the agent; with a workspace agent they leave your PC to the model you picked.', why: 'Agent runs need your click' },
}
