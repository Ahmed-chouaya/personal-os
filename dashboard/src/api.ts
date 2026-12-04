// The daemon injects a per-install token into the served page; every API call carries it as X-POS.
// (Older builds used the constant "1"; a local process can no longer pretend to be the dashboard.)
export const apiToken = () => document.querySelector<HTMLMetaElement>('meta[name="pos-token"]')?.content ?? ''
export async function api<T>(path: string, method = 'GET', body?: unknown): Promise<T> {
  const res = await fetch(`/api${path}`, {
    method,
    headers: { 'X-POS': apiToken(), 'Content-Type': 'application/json' },
    body: body === undefined ? undefined : JSON.stringify(body),
  })
  if (!res.ok) throw new Error((await res.text()) || res.statusText)
  return res.json() as Promise<T>
}

export interface Job {
  id: number
  source: 'user' | 'auto'
  kind: string
  topic: string | null
  title: string
  prompt: string
  sent_prompt: string | null
  priority: number
  state: 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled'
  created_at: number
  started_at: number | null
  finished_at: number | null
  attempts: number
  error: string | null
  output: string | null
  num_turns: number | null
  cost_usd: number | null
  score: number | null
  score_reason: string | null
  score_note: string | null
  thread_id: number | null
  dismissed_at: number | null
  model: string | null
  effort: string | null
  /** JSON list of { name, kind, mime, size, file } */
  attachments: string | null
  /** v5: the issue and agent of an agent_run. */
  issue_id?: number | null
  agent_id?: number | null
  /** v5 wakeups: a queued run does not start before this epoch second. */
  not_before?: number | null
  failure_reason?: string | null
  steps?: { tool: string; detail: string }[]
  deliverables?: Deliverable[]
}

/** A file a studio job made (`/deliverables/<id>`): images and video show inline, the rest download. */
export interface Deliverable { id: number; job_id: number; name: string; mime: string; size: number; created_at?: number }

export interface Status {
  now: number
  gate: string | null
  scheduler: string | null
  usage: { utilization: number; resets_at: number; observed_at: number } | null
  rejected_until: number
  running: Job | null
  queued: number
  inbox: number
  brief: Job | null
  topics: { name: string; paused: boolean }[]
  data_dir: string
  projects_root: string
}

export interface Action {
  id: number
  job_id: number | null
  platform: 'linkedin' | 'x' | 'reddit'
  text: string
  title: string | null
  subreddit: string | null
  run_at: number
  state: string
  result: string | null
  error: string | null
  executed_at: number | null
  creative_job_id: number | null
  deliverable_id?: number | null
  /** v4.8: the action kind and the attached file's facts. */
  kind?: 'text' | 'image' | 'video' | null
  step?: string | null
  deliverable_mime?: string | null
  deliverable_name?: string | null
  deliverable_size?: number | null
}

export interface Opportunity {
  id: number
  job_id: number | null
  title: string
  status: 'new' | 'validating' | 'validated' | 'dropped'
  notes: string
  updated_at: number
  /** Set once it was promoted to an issue. */
  issue_id?: number | null
}

export interface Proposal {
  id: number
  thread_id: number
  job_id: number
  kind: 'research' | 'read' | 'post' | 'memory' | 'creative' | 'studio' | 'create_issue'
  payload: Record<string, unknown>
  state: string
  result_job_id?: number | null
  error?: string | null
  created_at?: number
  thread_title?: string
}

export interface LogEvent {
  id: number
  ts: number
  job_id: number | null
  kind: string
  message: string
}

// v5: issues, agents and their runs.
export interface Autopilot {
  id: number
  kind: string
  agent_id: number | null
  /** v5 projects: the project an eng_review autopilot reviews. */
  project_id: number | null
  every_days: number
  hour: number
  enabled: number
  next_at: number
  fail_streak: number
  last_run_id: number | null
  paused_reason: string | null
  created_at: number
  updated_at: number
}

export interface Issue {
  id: number
  key: string
  title: string
  description: string
  status: 'todo' | 'in_progress' | 'in_review' | 'blocked' | 'done' | 'cancelled'
  priority: 'none' | 'urgent' | 'high' | 'medium' | 'low'
  assignee_agent: number | null
  private: number
  thread_id: number | null
  created_at: number
  updated_at: number
  run_state: 'none' | 'queued' | 'running'
  last_run_id: number | null
  /** v5 projects: the project a run on this issue works on. */
  project_id: number | null
  /** v5 projects: the opportunity this issue was promoted from. */
  opportunity_id: number | null
  /** v5 wakeups: a queued run's due time and its job id, when it is in the future. */
  scheduled_for?: number | null
  scheduled_job_id?: number | null
}

/** v5 labels: a tag on issues. */
export interface Squad { id: number; name: string; description: string; agents: number }
export interface Member { id: number; name: string; role: string; email: string; notes: string }

export interface Theme { slug: string; name: string; contrast: number }

export interface Skill { slug: string; title: string; note: string; enabled: boolean; licence: string; files: number; size: number }

export interface Label { id: number; name: string; color: string; open_issues?: number }

/** A page of issues; `next` is the cursor for "Load more" (null = no more). */
export interface IssuePage { items: IssueRow[]; next: number | null }
export type IssueRow = Issue & { labels: Label[] }

export interface IssueCounts { all: number; open: number; inbox: number; running: number; you: number }

export interface AnalyticsDay { date: string; runs: number; succeeded: number; failed: number; cancelled: number; cost: number }
export interface Runtimes {
  checked_at: number | null
  claude: { bin: string; result: { ok: boolean | null; version: string | null; error: string | null } }
  opencode: { bin: string; result: { ok: boolean | null; version: string | null; error: string | null } } | null
  models: { probed_at: number | null; count: number | null; engines: Record<string, number> | null; errors: string[] }
  sandbox: { enabled: boolean; canary: { ok: boolean; reason: string; version: string | null; note: string }; probe: { probe: string; bwrap?: { path: string; exists: boolean }; socat?: { path: string; exists: boolean } } }
  data: { dir: string; free_bytes: number | null }
}

export interface Analytics {
  days: AnalyticsDay[]
  kinds: { kind: string; runs: number; cost: number }[]
  agents: { agent_id: number; name: string; runs: number; succeeded: number; failed: number; cost: number }[]
  totals: { runs: number; succeeded: number; failed: number; cancelled: number; cost: number; issues_opened: number; issues_done: number }
}

/** A saved view's filter: exactly the issue-list parameters the daemon accepts. */
export interface ViewQuery { status?: string; assignee?: string | number; label?: number; run?: boolean; q?: string }
export interface SavedView { id: number; name: string; query: ViewQuery; mode: 'list' | 'board'; position: number }

/** A repo the daemon mirrors and hands to a run as a sanitized checkout. */
export interface Project {
  id: number
  slug: string
  name: string
  source: string
  kind: 'local' | 'github'
  default_branch: string | null
  last_snapshot_at: number | null
  last_sha: string | null
  open_issues: number
}

export interface Agent {
  id: number
  slug: string
  name: string
  emoji: string
  instructions: string
  model: string | null
  effort: string | null
  skills: string
  profile: 'none' | 'web' | 'workspace'
  private_context: number
  builtin: number
  /** v6 squads: the agent's squad, when it is in one. */
  squad_id?: number | null
  available?: boolean
  reason?: string
}

export interface Comment {
  id: number
  issue_id: number
  body: string
  attachments: string
  created_at: number
  /** v5 phase 2: "author" or "agent", and the run that wrote it. */
  source?: 'author' | 'agent'
  author_run_id?: number | null
}

export interface IssueDetail {
  issue: Issue
  comments: Comment[]
  runs: Job[]
  deliverables: Deliverable[]
  events: (LogEvent & { issue_id?: number })[]
  labels: Label[]
}

export interface Tool {
  slug: string
  toolkit: string
  name: string
  description: string
  read_only: boolean
  perm: 'blocked' | 'allowed'
}

export const DEPARTMENT: Record<string, string> = {
  brief: 'Executive', weekly_review: 'Executive', eng_review: 'Engineering', drafts: 'Personal brand',
  github_profile: 'Personal brand', research: 'Business and growth', career: 'Career', ideas: 'Innovation',
  task: 'Tasks you started', chat: 'Chat', creative: 'Chat', read: 'Chat', studio: 'Studio',
}

// Jobs that saw private data (email, memory, code): their links render as text, never clickable.
export const PRIVATE_KINDS = ['brief', 'weekly_review', 'eng_review', 'drafts', 'github_profile', 'career', 'chat']

export const fmt = (ts: number | null | undefined) =>
  ts ? new Date(ts * 1000).toLocaleString(undefined, { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }) : ''

export const clock = (ts: number) => new Date(ts * 1000).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })

/** "12m", "3h", "2d" */
export function ago(ts: number | null | undefined, now = Date.now() / 1000) {
  if (!ts) return ''
  const s = Math.max(0, now - ts)
  if (s < 60) return 'now'
  if (s < 3600) return `${Math.floor(s / 60)}m`
  if (s < 86400) return `${Math.floor(s / 3600)}h`
  return `${Math.floor(s / 86400)}d`
}

export const dayLabel = (ts: number) => {
  const d = new Date(ts * 1000), today = new Date()
  const y = new Date(); y.setDate(today.getDate() - 1)
  const long = d.toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' })
  if (d.toDateString() === today.toDateString()) return `Today, ${long}`
  if (d.toDateString() === y.toDateString()) return `Yesterday, ${long}`
  return long
}
