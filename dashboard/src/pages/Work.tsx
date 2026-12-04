import { useEffect, useRef, useState } from 'react'
import { Plus, Play, RotateCcw, Paperclip } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Badge } from '@/components/ui/badge'
import { api, ago, type Agent, type Comment, type Issue, type IssueDetail, type Job, type LogEvent, type Project } from '../api'
import { Deliverables } from '../parts'
import type { PageProps } from '../App'
import { Column, GroupLabel, Header, ListItem } from '../shell'
import { Dot, Empty, Section, friendlyError, useFetch } from '../ui'
import { toast } from 'sonner'

const STATUS: Record<string, [string, 'run' | 'needs' | 'bad' | 'ok' | 'faint']> = {
  todo: ['To do', 'faint'],
  in_progress: ['Running', 'run'],
  in_review: ['In review', 'needs'],
  blocked: ['Blocked', 'bad'],
  done: ['Done', 'ok'],
  cancelled: ['Cancelled', 'faint'],
}
const PRIORITY = ['none', 'urgent', 'high', 'medium', 'low'] as const

type Filter = 'all' | 'you' | 'running' | 'inbox'

export default function Work({ tick, nav, param, status: _s, runSteps }: PageProps) {
  const [filter, setFilter] = useState<Filter>('all')
  const issues = useFetch<Issue[]>(`/issues${filter === 'you' ? '?assignee=you' : ''}`, tick)
  const agents = useFetch<Agent[]>('/agents', tick)
  const projects = useFetch<Project[]>('/projects', tick)
  const fromUrl = param && /^\d+$/.test(param) ? Number(param) : null
  const [sel, setSel] = useState<number | null>(fromUrl)
  const [creating, setCreating] = useState(false)
  useEffect(() => { if (fromUrl !== null) { setSel(fromUrl); setCreating(false) } }, [fromUrl])
  const all = issues.data ?? []
  const inList = (i: Issue) => {
    if (filter === 'you') return i.assignee_agent === null
    if (filter === 'running') return i.run_state !== 'none'
    if (filter === 'inbox') return i.status === 'in_review'
    return true
  }
  const list = all.filter(inList).filter(i => i.status !== 'cancelled' || filter === 'all')
  const counts = {
    all: all.filter(i => i.status !== 'done' && i.status !== 'cancelled').length,
    you: all.filter(i => i.assignee_agent === null && i.status !== 'done' && i.status !== 'cancelled').length,
    running: all.filter(i => i.run_state !== 'none').length,
    inbox: all.filter(i => i.status === 'in_review').length,
  }
  const agentName = (id: number | null) => (id === null ? 'you' : agents.data?.find(a => a.id === id)?.name ?? `agent ${id}`)
  return (
    <>
      <Column title="Work" width="w-[300px]" actions={<Button variant="outline" size="icon" className="size-8" aria-label="New issue" onClick={() => { setCreating(true); setSel(null) }}><Plus className="size-4" /></Button>}>
        <GroupLabel>Issues</GroupLabel>
        {([['inbox', 'Inbox', counts.inbox], ['running', 'Running', counts.running], ['all', 'All issues', counts.all], ['you', 'My issues', counts.you]] as [Filter, string, number][]).map(([id, label, n]) => (
          <ListItem key={id} title={label} selected={filter === id} meta={String(n)} onClick={() => { setFilter(id); setSel(null) }} />
        ))}
        <GroupLabel>Agents</GroupLabel>
        <div className="flex flex-wrap gap-1.5 px-4 py-1">
          {(agents.data ?? []).map(a => <Badge key={a.id} variant="secondary" title={a.available === false ? a.reason : a.profile}>{a.emoji} {a.name}</Badge>)}
        </div>
        <div className="mt-3 border-t px-4 pt-3"><a className="text-sm text-muted-foreground underline underline-offset-4 hover:text-foreground" href="#/team">Manage agents</a></div>
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Work" title={creating ? 'New issue' : sel !== null ? (all.find(i => i.id === sel)?.key ?? 'Issue') : filter === 'inbox' ? 'Inbox' : filter === 'running' ? 'Running' : filter === 'you' ? 'My issues' : 'All issues'}>
          <Button variant="outline" size="sm" onClick={() => { setCreating(true); setSel(null) }}><Plus className="size-4" />New issue</Button>
        </Header>
        <div className="flex-1 overflow-auto">
          {creating ? <NewIssue agents={agents.data ?? []} projects={projects.data ?? []} onDone={id => { setCreating(false); setSel(id); nav(`work/${id}`) }} />
            : sel !== null ? <IssueView key={sel} id={sel} tick={tick} runSteps={runSteps} agents={agents.data ?? []} projects={projects.data ?? []} nav={nav} />
            : <Section f={issues}>{() => list.length === 0
              ? <Empty title={filter === 'inbox' ? 'Nothing waits for your review.' : filter === 'running' ? 'No agent is running.' : 'No issues yet.'}>Ask the chat for something, and accept its “Create it” card. Or <button type="button" className="underline" onClick={() => setCreating(true)}>open an issue yourself</button>.</Empty>
              : <ul className="divide-y">
                {list.map(i => {
                  const [label, tone] = STATUS[i.status] ?? [i.status, 'faint']
                  return (
                    <li key={i.id}>
                      <button type="button" onClick={() => { setSel(i.id); nav(`work/${i.id}`) }} className="flex w-full items-start gap-3 px-5 py-3 text-left hover:bg-accent">
                        <span className="mt-1.5"><Dot tone={i.run_state !== 'none' ? 'run' : tone} /></span>
                        <span className="min-w-0 flex-1">
                          <span className="block truncate font-medium">{i.title}</span>
                          <span className="block truncate text-[13px] text-muted-foreground">{i.key} · {label} · {agentName(i.assignee_agent)}{i.private ? ' · private' : ''}</span>
                        </span>
                        <span className="text-xs whitespace-nowrap text-faint">{ago(i.updated_at)}</span>
                      </button>
                    </li>
                  )
                })}
              </ul>}
            </Section>}
        </div>
      </section>
    </>
  )
}

/** One issue: description, activity, agent runs and files, comment box, properties. */
function IssueView({ id, tick, runSteps, agents, projects, nav }: { id: number; tick: number; runSteps: Record<number, { id?: string; tool?: string; detail?: string; state?: string }[]>; agents: Agent[]; projects: Project[]; nav: (p: string) => void }) {
  const d = useFetch<IssueDetail>(`/issues/${id}`, tick)
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const [text, setText] = useState('')
  const [files, setFiles] = useState<{ id?: string; name: string; status: 'uploading' | 'ready' | 'error'; error?: string }[]>([])
  const pick = useRef<HTMLInputElement>(null)
  const detail = d.data
  const issue = detail?.issue
  const agent = agents.find(a => a.id === issue?.assignee_agent)
  const reload = () => d.reload()
  const act = (fn: () => Promise<unknown>) => { setBusy(true); setErr(null); fn().then(() => { reload() }, e => setErr(friendlyError(String(e?.message ?? e)))).finally(() => setBusy(false)) }
  const patch = (body: Record<string, unknown>) => act(() => api(`/issues/${id}`, 'PUT', body))
  const add = async (list: FileList) => {
    for (const f of [...list].slice(0, 4 - files.filter(x => x.status !== 'error').length)) {
      const row = { name: f.name, status: 'uploading' as const }
      setFiles(fs => [...fs, row])
      try {
        const r = await fetch(`/api/uploads?name=${encodeURIComponent(f.name)}`, { method: 'POST', headers: { 'X-POS': '1' }, body: f })
        if (!r.ok) throw new Error(await r.text())
        const v = await r.json()
        setFiles(fs => fs.map(x => (x === row ? { ...x, id: v.id, status: 'ready' } : x)))
      } catch (e) {
        setFiles(fs => fs.map(x => (x === row ? { ...x, status: 'error', error: String((e as Error).message) } : x)))
      }
    }
  }
  const comment = () => {
    if (!text.trim()) return
    const ids = files.filter(f => f.id).map(f => f.id!)
    setBusy(true); setErr(null)
    api<{ id: number; job_id?: number | null; warnings?: string[] }>(`/issues/${id}/comments`, 'POST', { body: text, attachments: ids })
      .then(r => {
        // The comment is stored whatever happened to a mention; a warning, never lost text.
        setText(''); setFiles([])
        if (r.warnings?.length) toast.warning('Comment saved', { description: r.warnings.join(' ') })
        else if (r.job_id) toast.success('Run queued')
        reload()
      }, e => setErr(friendlyError(e)))
      .finally(() => setBusy(false))
  }
  if (!issue) return <Section f={d}>{() => null}</Section>
  const running = issue.run_state !== 'none'
  const total = (detail?.runs ?? []).reduce((n, r) => n + (r.cost_usd ?? 0), 0)
  return (
    <div className="mx-auto flex max-w-3xl flex-col gap-5 px-6 py-5">
      <div>
        <div className="flex items-center gap-2 text-sm text-muted-foreground">
          <span className="font-mono">{issue.key}</span>
          <span>·</span>
          <span>{STATUS[issue.status]?.[0] ?? issue.status}</span>
          {issue.private === 1 && <Badge variant="secondary">private</Badge>}
          {issue.run_state !== 'none' && <Badge variant="secondary">{issue.run_state === 'running' ? 'run active' : 'run queued'}</Badge>}
          {issue.project_id !== null && <a className="underline decoration-dotted" href="#/projects" title="This run works on a copy of the project">{projects.find(p => p.id === issue.project_id)?.name ?? 'project removed'}</a>}
          {issue.opportunity_id !== null && <span>from an opportunity</span>}
        </div>
        <h2 className="mt-1 text-2xl font-semibold tracking-tight text-balance">{issue.title}</h2>
        {issue.description && <p className="mt-2 whitespace-pre-wrap text-[15px] leading-7 text-foreground/90">{issue.description}</p>}
        {issue.private === 1 && (
          <div className="mt-3 flex flex-wrap items-center gap-2 rounded-xl border border-needs/30 bg-needs/10 px-3 py-2 text-sm text-needs">
            <span>This issue is private: a workspace agent (the Studio) cannot take it. Copy the brief into a fresh issue to run it.</span>
            <Button size="sm" variant="outline" onClick={() => {
              const studio = agents.find(a => a.profile === 'workspace' && a.available !== false)
              act(() => api<{ id: number }>(`/issues/${id}/duplicate`, 'POST', { assignee: studio?.id ?? null }).then(r => nav(`work/${r.id}`)))
            }}>Copy for the Studio</Button>
          </div>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Select value={issue.status} onValueChange={v => patch({ status: v })}><SelectTrigger className="h-8 w-36" aria-label="Status"><SelectValue /></SelectTrigger>
          <SelectContent>{Object.entries(STATUS).map(([k, [label]]) => <SelectItem key={k} value={k}>{label}</SelectItem>)}</SelectContent></Select>
        <Select value={String(issue.assignee_agent ?? 'you')} onValueChange={v => patch({ assignee: v === 'you' ? null : Number(v) })}><SelectTrigger className="h-8 w-44" aria-label="Assignee"><SelectValue /></SelectTrigger>
          <SelectContent><SelectItem value="you">You</SelectItem>{agents.map(a => <SelectItem key={a.id} value={String(a.id)} disabled={a.available === false}>{a.name}{a.available === false ? ' (unavailable)' : ''}</SelectItem>)}</SelectContent></Select>
        <Select value={issue.priority} onValueChange={v => patch({ priority: v })}><SelectTrigger className="h-8 w-32" aria-label="Priority"><SelectValue /></SelectTrigger>
          <SelectContent>{PRIORITY.map(p => <SelectItem key={p} value={p}>{p}</SelectItem>)}</SelectContent></Select>
        <Select value={issue.project_id === null ? 'none' : String(issue.project_id)} onValueChange={v => patch({ project_id: v === 'none' ? null : Number(v) })} disabled={running}>
          <SelectTrigger className="h-8 w-44" aria-label="Project"><SelectValue /></SelectTrigger>
          <SelectContent><SelectItem value="none">No project</SelectItem>{projects.map(p => <SelectItem key={p.id} value={String(p.id)}>{p.name}</SelectItem>)}</SelectContent>
        </Select>
        {agent && issue.assignee_agent !== null && <Button size="sm" disabled={busy || running} onClick={() => act(() => api(`/issues/${id}/run`, 'POST'))}><Play className="size-4" />Run</Button>}
        {issue.status === 'done' || issue.status === 'cancelled' ? null : null}
        <span className="flex-1" />
        {total > 0 && <span className="text-xs text-muted-foreground">${total.toFixed(2)} so far</span>}
      </div>
      {err && <p role="alert" className="text-sm text-bad">{err}</p>}

      <section aria-label="Activity" className="flex flex-col gap-4">
        <h3 className="text-sm font-semibold text-muted-foreground">Activity</h3>
        {(detail?.events ?? []).length === 0 && <p className="text-sm text-muted-foreground">Nothing yet.</p>}
        <Timeline detail={detail!} runSteps={runSteps} agents={agents} nav={nav} />
      </section>

      <section aria-label="Comment" className="rounded-2xl border bg-card">
        <Textarea rows={3} value={text} onChange={e => setText(e.target.value)} placeholder="Add a comment, or @slug on its own line to ask an agent…" aria-label="Comment" className="border-0 focus-visible:ring-0" />
        <div className="flex flex-wrap items-center gap-2 border-t px-3 py-2">
          <input ref={pick} type="file" multiple accept="image/png,image/jpeg,image/gif,image/webp,video/mp4,video/webm,video/quicktime,application/pdf,.txt,.md,.csv,.json,.yaml,.yml,.toml,.xml,.html,.css,.js,.jsx,.ts,.tsx,.py,.rs,.go,.java,.rb,.php,.sh,.sql,.log" className="hidden" onChange={e => { if (e.target.files) void add(e.target.files); e.target.value = '' }} />
          <Button variant="ghost" size="sm" onClick={() => pick.current?.click()}><Paperclip className="size-4" />Attach</Button>
          {files.map((f, i) => <span key={i} className={f.status === 'error' ? 'text-xs text-bad' : 'text-xs text-muted-foreground'}>{f.status === 'error' ? `${f.name}: ${f.error}` : f.status === 'uploading' ? `${f.name}…` : f.name}</span>)}
          <span className="flex-1" />
          <Button size="sm" disabled={busy || !text.trim() || files.some(f => f.status === 'uploading')} onClick={comment}>Comment</Button>
        </div>
      </section>
    </div>
  )
}

const RUN_STATE: Record<string, [string, 'run' | 'needs' | 'bad' | 'ok' | 'faint']> = { queued: ['Queued', 'faint'], running: ['Running', 'run'], succeeded: ['Finished', 'ok'], failed: ['Failed', 'bad'], cancelled: ['Cancelled', 'faint'] }

/** Comments, runs (with live steps), status changes and files, oldest first. */
function Timeline({ detail, runSteps, agents, nav: _nav }: { detail: IssueDetail; runSteps: Record<number, { id?: string; tool?: string; detail?: string; state?: string }[]>; agents: Agent[]; nav: (p: string) => void }) {
  const rows: { ts: number; node: React.ReactNode }[] = []
  for (const c of detail.comments) {
    let atts: { name: string; kind: string }[] = []
    try { atts = JSON.parse(c.attachments) } catch { /* ignore */ }
    rows.push({ ts: c.created_at, node: <div key={`c${c.id}`} className={c.source === 'agent' ? 'rounded-2xl border border-dashed bg-muted/30 p-3 text-sm' : 'rounded-2xl bg-muted/50 p-3 text-sm'}>{c.source === 'agent' && <p className="mb-1 text-xs font-medium text-muted-foreground">Agent</p>}<p className="whitespace-pre-wrap">{c.body}</p>{atts.length > 0 && <p className="mt-1 text-xs text-muted-foreground">Attached: {atts.map(a => a.name).join(', ')}</p>}</div> })
  }
  for (const r of detail.runs) {
    const [label, tone] = RUN_STATE[r.state] ?? [r.state, 'faint']
    const steps = runSteps[r.id] ?? []
    rows.push({
      ts: r.finished_at ?? r.started_at ?? r.created_at,
      node: (
        <div key={`r${r.id}`} className="rounded-2xl border p-3">
          <div className="flex items-center gap-2 text-sm"><Dot tone={tone} /><span className="font-medium">{label}</span><span className="text-muted-foreground">{agents.find(a => a.id === r.agent_id)?.name ?? ''}</span><span className="text-muted-foreground">{r.model ?? ''}</span><span className="flex-1" /><span className="text-xs text-faint">{ago(r.finished_at ?? r.started_at ?? r.created_at)}</span></div>
          {steps.length > 0 && <ol className="mt-2 flex flex-col gap-0.5 text-xs text-muted-foreground">{steps.slice(-8).map((s, i) => <li key={`${s.id ?? i}`} className="truncate"><span className="font-medium text-foreground">{s.tool ?? s.state}</span> {s.detail ?? ''}</li>)}</ol>}
          {r.output && r.state !== 'running' && <p className="mt-2 max-h-64 overflow-auto whitespace-pre-wrap text-[13.5px] leading-6 text-foreground/90">{r.output}</p>}
          {r.state === 'failed' && r.error && <p className="mt-2 text-sm text-bad">{r.error}</p>}
          {r.state === 'failed' && <Button size="sm" variant="outline" className="mt-2" onClick={() => api<{ job_id?: number }>(`/jobs/${r.id}/retry`, 'POST').then(v => { if (v.job_id) location.reload(); else toast.warning('Not queued', { description: 'This run cannot be retried now.' }) }, e => toast.error('Not queued', { description: friendlyError(e) }))}><RotateCcw className="size-3.5" />Try again</Button>}
        </div>
      ),
    })
  }
  if (detail.deliverables.length > 0) {
    rows.push({ ts: detail.deliverables[0].created_at ?? 0, node: <Deliverables key="deliverables" items={detail.deliverables} jobId={detail.issue.last_run_id ?? 0} /> })
  }
  for (const e of detail.events) {
    if (e.kind === 'comment' || e.kind === 'created' || e.kind === 'queued') continue
    rows.push({ ts: e.ts, node: <p key={`e${e.id}`} className="text-xs text-muted-foreground">{new Date(e.ts * 1000).toLocaleString()} · {e.message}</p> })
  }
  rows.sort((a, b) => a.ts - b.ts)
  return <div className="flex flex-col gap-2">{rows.map(r => r.node)}</div>
}

/** Create an issue: title, brief, agent. An agent assignee starts a run. */
function NewIssue({ agents, projects, onDone }: { agents: Agent[]; projects: Project[]; onDone: (id: number) => void }) {
  const [title, setTitle] = useState('')
  const [description, setDescription] = useState('')
  const [assignee, setAssignee] = useState<string>('you')
  const [project, setProject] = useState('none')
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const submit = () => {
    if (!title.trim()) return
    setBusy(true); setErr(null)
    api<{ id: number }>('/issues', 'POST', { title, description, assignee: assignee === 'you' ? null : Number(assignee), project_id: project === 'none' ? null : Number(project) })
      .then(r => { toast.success(assignee === 'you' ? 'Issue created' : 'Issue created, run queued'); onDone(r.id) }, e => setErr(friendlyError(String(e.message)))).finally(() => setBusy(false))
  }
  return (
    <div className="mx-auto flex max-w-2xl flex-col gap-4 px-6 py-6">
      <div className="flex flex-col gap-2"><label className="text-sm font-medium" htmlFor="ni-title">Title</label>
        <Input id="ni-title" value={title} onChange={e => setTitle(e.target.value)} placeholder="What should be done?" autoFocus maxLength={200} /></div>
      <div className="flex flex-col gap-2"><label className="text-sm font-medium" htmlFor="ni-desc">Brief (the agent reads this)</label>
        <Textarea id="ni-desc" rows={6} value={description} onChange={e => setDescription(e.target.value)} placeholder="Outcome, constraints, which files to use…" /></div>
      <div className="flex flex-col gap-2"><label className="text-sm font-medium">Assigned to</label>
        <Select value={assignee} onValueChange={setAssignee}><SelectTrigger aria-label="Assigned to" className="w-64"><SelectValue /></SelectTrigger>
          <SelectContent><SelectItem value="you">You</SelectItem>{agents.map(a => <SelectItem key={a.id} value={String(a.id)} disabled={a.available === false}>{a.emoji} {a.name}{a.available === false ? ' (unavailable)' : ''}</SelectItem>)}</SelectContent></Select>
        <p className="text-xs text-muted-foreground">Assigning an agent starts a run straight away.</p></div>
      <div className="flex flex-col gap-2"><label className="text-sm font-medium">Project <span className="font-normal text-muted-foreground">(optional)</span></label>
        <Select value={project} onValueChange={setProject}><SelectTrigger aria-label="Project" className="w-64"><SelectValue /></SelectTrigger>
          <SelectContent><SelectItem value="none">No project</SelectItem>{projects.map(p => <SelectItem key={p.id} value={String(p.id)}>{p.name}</SelectItem>)}</SelectContent></Select>
        <p className="text-xs text-muted-foreground">A run gets a disposable copy of its branch, never your working tree.</p></div>
      {err && <p role="alert" className="text-sm text-bad">{err}</p>}
      <div className="flex gap-2"><Button onClick={submit} disabled={busy || !title.trim()}>Create</Button><span className="flex-1" /><Button variant="ghost" onClick={() => location.hash = '/work'}>Cancel</Button></div>
    </div>
  )
}

export type { Issue, Comment, Job, LogEvent }
