import { useEffect, useRef, useState } from 'react'
import { Plus, Play, RotateCcw, Paperclip } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Badge } from '@/components/ui/badge'
import { api, apiToken, ago, fmt, type Agent, type Comment, type Issue, type IssueCounts, type IssueDetail, type IssuePage, type IssueRow, type Job, type Label, type LogEvent, type Project, type SavedView, type ViewQuery } from '../api'
import { Deliverables } from '../parts'
import type { PageProps } from '../App'
import { Column, GroupLabel, Header, ListItem } from '../shell'
import { Dot, Empty, Section, friendlyError, useFetch } from '../ui'
import { hintFor } from '../shortcuts'
import { usePageAction } from '../keys'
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

type Builtin = 'all' | 'you' | 'running' | 'inbox'
const BUILTINS: [Builtin, string, ViewQuery][] = [
  ['inbox', 'Inbox', { status: 'in_review' }],
  ['running', 'Running', { run: true }],
  ['all', 'All issues', {}],
  ['you', 'My issues', { assignee: 'you' }],
]
const BOARD: [string, string][] = [['todo', 'To do'], ['in_progress', 'In progress'], ['in_review', 'In review'], ['blocked', 'Blocked'], ['done', 'Done']]

function queryParams(q: ViewQuery, extra: Record<string, string> = {}) {
  const p = new URLSearchParams()
  if (q.status) p.set('status', q.status)
  if (q.assignee !== undefined) p.set('assignee', String(q.assignee))
  if (q.label !== undefined) p.set('label', String(q.label))
  if (q.run) p.set('run', '1')
  if (q.q) p.set('q', q.q)
  for (const [k, v] of Object.entries(extra)) p.set(k, v)
  return p.toString()
}

/** Debounce daemon ticks: a streaming run should not re-run the five board queries every event. */
function useDebounced(tick: number, ms: number) {
  const [v, setV] = useState(tick)
  useEffect(() => { const t = setTimeout(() => setV(tick), ms); return () => clearTimeout(t) }, [tick, ms])
  return v
}

type WorkPrefs = { builtin: Builtin; viewId: number | null; label: string; q: string; board: boolean }

/** The list/board choice and the filters survive leaving the page (Work unmounts on navigation). */
function readPrefs(): WorkPrefs {
  try {
    const p = JSON.parse(localStorage.getItem('pos.work') ?? '{}') as Partial<WorkPrefs>
    return {
      builtin: BUILTINS.some(b => b[0] === p.builtin) ? (p.builtin as Builtin) : 'all',
      viewId: typeof p.viewId === 'number' ? p.viewId : null,
      label: typeof p.label === 'string' ? p.label : 'none',
      q: typeof p.q === 'string' ? p.q : '',
      board: p.board === true,
    }
  } catch {
    return { builtin: 'all', viewId: null, label: 'none', q: '', board: false }
  }
}

export default function Work({ tick, nav, param, status: _s, runSteps }: PageProps) {
  const [prefs] = useState(readPrefs)
  const agents = useFetch<Agent[]>('/agents', tick)
  const projects = useFetch<Project[]>('/projects', tick)
  const labelsF = useFetch<Label[]>('/labels', tick)
  const views = useFetch<SavedView[]>('/views', tick)
  const counts = useFetch<IssueCounts>('/issues/counts', tick)
  const fromUrl = param && /^\d+$/.test(param) ? Number(param) : null
  const [sel, setSel] = useState<number | null>(fromUrl)
  const [creating, setCreating] = useState(false)
  const [builtin, setBuiltin] = useState<Builtin>(prefs.builtin)
  const [viewId, setViewId] = useState<number | null>(prefs.viewId)
  const [label, setLabel] = useState(prefs.label)
  const [q, setQ] = useState(prefs.q)
  const [board, setBoard] = useState(prefs.board)
  const [rows, setRows] = useState<IssueRow[]>([])
  const [next, setNext] = useState<number | null>(null)
  const [err, setErr] = useState('')
  const [viewName, setViewName] = useState('')
  const rowsRef = useRef<IssueRow[]>([])
  const countsRef = useRef(counts)
  useEffect(() => { rowsRef.current = rows }, [rows])
  useEffect(() => { countsRef.current = counts }, [counts])
  // Typed issue events patch the loaded list in place; the handler claims the event so the tab
  // does not refetch every endpoint. The open detail and the board still use the tick.
  useEffect(() => {
    const on = (e: Event) => {
      const d = (e as CustomEvent).detail as { event?: string; id?: number; data?: Partial<IssueRow> }
      if (d?.event !== 'issue' || board || sel !== null || typeof d.id !== 'number') return
      if (!rowsRef.current.some(r => r.id === d.id)) return
      setRows(prev => prev.map(r => (r.id === d.id ? { ...r, ...d.data } : r)))
      countsRef.current.reload?.()
      e.preventDefault()
    }
    addEventListener('pos:event', on)
    return () => removeEventListener('pos:event', on)
  }, [board, sel])
  useEffect(() => { if (fromUrl !== null) { setSel(fromUrl); setCreating(false) } else { setSel(null) } }, [fromUrl])
  // #/work/inbox is the one way go.review asks for the Inbox filter (works mounted or not).
  useEffect(() => { if (param === 'inbox') { setBuiltin('inbox'); setViewId(null); setLabel('none'); setQ(''); setSel(null) } }, [param])
  const saved = views.data?.find(v => v.id === viewId)
  // Remember the list/board choice and filters for the next visit.
  useEffect(() => {
    try { localStorage.setItem('pos.work', JSON.stringify({ builtin, viewId, label, q, board })) } catch { /* private window */ }
  }, [builtin, viewId, label, q, board])
  // A saved view that was deleted stops being selected.
  useEffect(() => {
    if (viewId !== null && views.data && !views.data.some(v => v.id === viewId)) setViewId(null)
  }, [viewId, views.data])
  const base: ViewQuery = saved?.query ?? BUILTINS.find(b => b[0] === builtin)![2]
  const filter: ViewQuery = { ...base, ...(label !== 'none' ? { label: Number(label) } : {}), ...(q.trim() ? { q: q.trim() } : {}) }
  const key = JSON.stringify(filter)
  const keyRef = useRef('')
  // One hook, always called: the board's debounced tick.
  const boardTick = useDebounced(tick, 2000)

  // Page one; on a tick keep the extra pages the author loaded, deduped by id.
  useEffect(() => {
    let live = true
    const reset = keyRef.current !== key
    keyRef.current = key
    api<IssuePage>(`/issues?${queryParams(filter, { limit: '50' })}`)
      .then(r => { if (!live) return; setNext(r.next); setRows(prev => {
        if (reset) return r.items
        const fresh = new Set(r.items.map(i => i.id))
        return [...r.items, ...prev.filter(i => !fresh.has(i.id))]
      }) }, e => { if (live) setErr(friendlyError(e)) })
    return () => { live = false }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tick, key])

  // Switching filters keeps the layout: only a saved view imposes its own list/board mode.
  const choose = (b: Builtin) => { setBuiltin(b); setViewId(null); setLabel('none'); setQ(''); setSel(null); setErr('') }
  const chooseView = (v: SavedView) => { setViewId(v.id); setBoard(v.mode === 'board'); setLabel('none'); setQ(''); setSel(null); setErr('') }

  // The board action is page-scoped: the dispatcher calls it only while Work is mounted.
  usePageAction('work.board', () => setBoard(b => !b))

  const more = () => {
    if (!next) return
    api<IssuePage>(`/issues?${queryParams(filter, { limit: '50', before: String(next) })}`)
      .then(r => { setRows(prev => { const seen = new Set(prev.map(i => i.id)); return [...prev, ...r.items.filter(i => !seen.has(i.id))] }); setNext(r.next) }, e => setErr(friendlyError(e)))
  }
  const saveView = () => {
    if (!viewName.trim()) return
    api<{ id: number }>('/views', 'POST', { name: viewName.trim(), query: filter, mode: board ? 'board' : 'list' })
      .then(() => { setViewName(''); views.reload?.() }, e => setErr(friendlyError(e)))
  }
  const deleteView = (id: number) => api(`/views/${id}/delete`, 'POST').then(() => { if (viewId === id) setViewId(null); views.reload?.() }, e => setErr(friendlyError(e)))
  const renameView = (v: SavedView) => {
    const name = prompt('View name', v.name)
    if (name?.trim()) api(`/views/${v.id}`, 'PUT', { name: name.trim() }).then(() => views.reload?.(), e => setErr(friendlyError(e)))
  }

  const labelName = (id: number | null) => (id === null ? 'you' : agents.data?.find(a => a.id === id)?.name ?? `agent ${id}`)
  return (
    <>
      <Column title="Work" width="w-[300px]" actions={<Button variant="outline" size="icon" className="size-8" aria-label="New issue" onClick={() => { setCreating(true); setSel(null) }}><Plus className="size-4" /></Button>}>
        <GroupLabel>Issues</GroupLabel>
        {BUILTINS.map(([id, name]) => <ListItem key={id} title={name} selected={viewId === null && builtin === id} meta={String(counts.data?.[id === 'you' ? 'you' : id] ?? 0)} onClick={() => choose(id)} />)}
        <GroupLabel>Views</GroupLabel>
        {(views.data ?? []).length === 0 && <p className="px-4 py-1 text-xs text-muted-foreground">Filter the list, then save it as a view.</p>}
        {(views.data ?? []).map(v => <div key={v.id} className="group flex items-center">
          <ListItem title={v.name} selected={viewId === v.id} meta={v.mode === 'board' ? 'Board' : undefined} onClick={() => chooseView(v)} />
          <button className="mr-2 hidden text-xs text-faint hover:text-foreground group-hover:block" aria-label={`Rename ${v.name}`} onClick={() => renameView(v)}>rename</button>
          <button className="mr-3 hidden text-xs text-bad group-hover:block" aria-label={`Delete ${v.name}`} onClick={() => deleteView(v.id)}>delete</button>
        </div>)}
        <div className="mt-2 border-t px-4 pt-3">
          <Input aria-label="View name" placeholder="Save this view…" value={viewName} onChange={e => setViewName(e.target.value)} className="h-8" />
          <div className="mt-1.5 flex items-center gap-1.5">
            <Button size="sm" variant="outline" disabled={!viewName.trim()} onClick={saveView}>Save {board ? 'board' : 'list'}</Button>
          </div>
        </div>
        <GroupLabel>Agents</GroupLabel>
        <div className="flex flex-wrap gap-1.5 px-4 py-1">
          {(agents.data ?? []).map(a => <Badge key={a.id} variant="secondary" title={a.available === false ? a.reason : a.profile}>{a.emoji} {a.name}</Badge>)}
        </div>
        <div className="mt-3 border-t px-4 pt-3"><a className="text-sm text-muted-foreground underline underline-offset-4 hover:text-foreground" href="#/team">Manage agents</a></div>
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Work" title={creating ? 'New issue' : sel !== null ? 'Issue' : saved?.name ?? BUILTINS.find(b => b[0] === builtin)![1]}>
          <div className="flex items-center gap-1.5">
            <Input aria-label="Search issues" placeholder="Search…" value={q} onChange={e => setQ(e.target.value)} className="h-8 w-40" />
            <select aria-label="Filter by label" className="h-8 rounded-md border bg-background px-2 text-sm text-foreground" value={label} onChange={e => setLabel(e.target.value)}>
              <option value="none">All labels</option>
              {(labelsF.data ?? []).map(l => <option key={l.id} value={String(l.id)}>{l.name}</option>)}
            </select>
            <Button variant={board ? 'default' : 'outline'} size="sm" aria-pressed={board} onClick={() => setBoard(b => !b)} title={`Toggle board (${hintFor('work.board')})`}>{board ? 'Board' : 'List'}</Button>
            <Button variant="outline" size="sm" onClick={() => { setCreating(true); setSel(null) }}><Plus className="size-4" />New issue</Button>
          </div>
        </Header>
        {err && <p role="alert" className="border-b px-5 py-2 text-sm text-bad">{err}</p>}
        <div className="flex min-h-0 flex-1 flex-col overflow-auto">
          {creating ? <NewIssue agents={agents.data ?? []} projects={projects.data ?? []} onDone={id => { setCreating(false); setSel(id); nav(`work/${id}`) }} />
            : sel !== null ? <IssueView key={sel} id={sel} tick={tick} runSteps={runSteps} agents={agents.data ?? []} projects={projects.data ?? []} labels={labelsF.data ?? []} nav={nav} />
            : board ? <Board filter={filter} tick={boardTick} labels={labelsF.data ?? []} onOpen={id => { setSel(id); nav(`work/${id}`) }} agents={agents.data ?? []} />
            : <div className="flex-1">
              {rows.length === 0 ? <Empty title="No issues here.">Ask the chat for something, or <button type="button" className="underline" onClick={() => setCreating(true)}>open an issue yourself</button>.</Empty>
                : <ul className="divide-y">
                  {rows.map(i => (
                    <li key={i.id}>
                      <button type="button" onClick={() => { setSel(i.id); nav(`work/${i.id}`) }} className="flex w-full items-start gap-3 px-5 py-3 text-left hover:bg-accent">
                        <span className="mt-1.5"><Dot tone={i.run_state !== 'none' ? 'run' : i.status === 'in_review' ? 'needs' : i.status === 'blocked' ? 'bad' : i.status === 'done' ? 'ok' : 'faint'} /></span>
                        <span className="min-w-0 flex-1">
                          <span className="block truncate font-medium">{i.title}</span>
                          <span className="mt-0.5 block truncate text-xs text-muted-foreground">{i.key} · {labelName(i.assignee_agent)} · {i.status.replace('_', ' ')}</span>
                          {i.labels.length > 0 && <span className="mt-1 flex flex-wrap gap-1">{i.labels.map(l => <LabelChip key={l.id} label={l} />)}</span>}
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>}
              {next !== null && <div className="p-4"><Button variant="outline" size="sm" onClick={more}>Load more</Button></div>}
            </div>}
        </div>
      </section>
    </>
  )
}

function LabelChip({ label }: { label: Label }) {
  const tone: Record<string, string> = { gray: 'bg-muted text-foreground', red: 'bg-red-500/15 text-red-700 dark:text-red-300', orange: 'bg-orange-500/15 text-orange-700 dark:text-orange-300', yellow: 'bg-yellow-500/15 text-yellow-700 dark:text-yellow-300', green: 'bg-green-500/15 text-green-700 dark:text-green-300', blue: 'bg-blue-500/15 text-blue-700 dark:text-blue-300', purple: 'bg-purple-500/15 text-purple-700 dark:text-purple-300', pink: 'bg-pink-500/15 text-pink-700 dark:text-pink-300' }
  return <span className={`inline-flex rounded-full px-1.5 py-0.5 text-[11px] font-medium ${tone[label.color] ?? tone.gray}`}>{label.name}</span>
}

/** Five status columns, each with its own cursor; the tick is already debounced by the page. */
function Board({ filter, tick, labels, agents, onOpen }: { filter: ViewQuery; tick: number; labels: Label[]; agents: Agent[]; onOpen: (id: number) => void }) {
  return <div className="flex gap-3 overflow-x-auto p-4">{BOARD.map(([status, name]) => <BoardColumn key={status} status={status} name={name} filter={filter} tick={tick} labels={labels} agents={agents} onOpen={onOpen} />)}</div>
}

function BoardColumn({ status, name, filter, tick, labels, agents, onOpen }: { status: string; name: string; filter: ViewQuery; tick: number; labels: Label[]; agents: Agent[]; onOpen: (id: number) => void }) {
  const [rows, setRows] = useState<IssueRow[]>([])
  const [next, setNext] = useState<number | null>(null)
  const [err, setErr] = useState('')
  const p = queryParams(filter, { status, limit: '20' })
  useEffect(() => {
    api<IssuePage>(`/issues?${p}`).then(r => { setRows(r.items); setNext(r.next); setErr('') }, e => setErr(friendlyError(e)))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tick, p])
  const more = () => { if (!next) return; api<IssuePage>(`/issues?${queryParams(filter, { status, limit: '20', before: String(next) })}`).then(r => { setRows(prev => { const seen = new Set(prev.map(i => i.id)); return [...prev, ...r.items.filter(i => !seen.has(i.id))] }); setNext(r.next) }) }
  const move = (id: number, to: string) => api(`/issues/${id}`, 'PUT', { status: to }).then(() => api<IssuePage>(`/issues?${p}`).then(r => { setRows(r.items); setNext(r.next) }), e => toast.error('Not moved', { description: friendlyError(e) }))
  void labels
  return (
    <div className="flex w-[260px] shrink-0 flex-col rounded-xl border bg-card">
      <div className="flex items-center gap-2 border-b px-3 py-2"><span className="text-sm font-semibold">{name}</span><span className="flex-1" /><span className="text-xs text-faint">{rows.length}</span></div>
      <div className="flex flex-1 flex-col gap-2 overflow-auto p-2">
        {err && <p className="text-xs text-bad">{err}</p>}
        {rows.map(i => (
          <div key={i.id} className="rounded-lg border p-2 text-sm">
            <button className="block w-full truncate text-left font-medium hover:underline" onClick={() => onOpen(i.id)}>{i.title}</button>
            <div className="mt-1 text-xs text-muted-foreground">{i.key} · {i.assignee_agent === null ? 'you' : agents.find(a => a.id === i.assignee_agent)?.name ?? `agent ${i.assignee_agent}`}</div>
            {i.labels.length > 0 && <div className="mt-1 flex flex-wrap gap-1">{i.labels.map(l => <LabelChip key={l.id} label={l} />)}</div>}
            <select aria-label={`Move ${i.key}`} className="mt-1.5 h-7 w-full rounded-md border bg-background px-1 text-xs" value={status} onChange={e => move(i.id, e.target.value)}>
              {BOARD.map(([s, n]) => <option key={s} value={s}>{n}</option>)}
            </select>
          </div>
        ))}
        {next !== null && <Button variant="ghost" size="sm" onClick={more}>Load more</Button>}
      </div>
    </div>
  )
}

function IssueView({ id, tick, runSteps, agents, projects, labels, nav }: { id: number; tick: number; runSteps: Record<number, { id?: string; tool?: string; detail?: string; state?: string }[]>; agents: Agent[]; projects: Project[]; labels: Label[]; nav: (p: string) => void }) {
  const d = useFetch<IssueDetail>(`/issues/${id}`, tick)
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const [text, setText] = useState('')
  const [files, setFiles] = useState<{ id?: string; name: string; status: 'uploading' | 'ready' | 'error'; error?: string }[]>([])
  const [runLater, setRunLater] = useState(false)
  const [wake, setWake] = useState('')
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
        const r = await fetch(`/api/uploads?name=${encodeURIComponent(f.name)}`, { method: 'POST', headers: { 'X-POS': apiToken() }, body: f })
        if (!r.ok) throw new Error(await r.text())
        const v = await r.json()
        setFiles(fs => fs.map(x => (x === row ? { ...x, id: v.id, status: 'ready' } : x)))
      } catch (e) {
        setFiles(fs => fs.map(x => (x === row ? { ...x, status: 'error', error: String((e as Error).message) } : x)))
      }
    }
  }
  // Tomorrow 09:00 local, the sensible default for "run later".
  const defaultWake = () => {
    const d = new Date(); d.setDate(d.getDate() + 1); d.setHours(9, 0, 0, 0)
    const p = (n: number) => String(n).padStart(2, '0')
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T09:00`
  }
  const schedule = () => {
    const t = Math.floor(new Date(wake).getTime() / 1000)
    if (!Number.isFinite(t)) { setErr('Pick a date and time.'); return }
    act(() => api(`/issues/${id}/run`, 'POST', { wake_at: t }).then(() => setRunLater(false)))
  }
  const cancelScheduled = () => {
    if (issue?.scheduled_job_id == null) return
    act(() => api(`/jobs/${issue.scheduled_job_id}/cancel`, 'POST'))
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
        <div className="mt-2 flex flex-wrap items-center gap-1.5" aria-label="Labels">
          {labels.map(l => {
            const on = (detail?.labels ?? []).some(x => x.id === l.id)
            return <button key={l.id} aria-pressed={on} onClick={() => {
              const ids = (detail?.labels ?? []).map(x => x.id)
              patch({ labels: on ? ids.filter(x => x !== l.id) : [...ids, l.id] })
            }} className={on ? 'opacity-100' : 'opacity-40 hover:opacity-70'}><LabelChip label={l} /></button>
          })}
          <a className="text-xs text-muted-foreground underline" href="#/settings/labels">labels</a>
        </div>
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
        <Select value={String(issue.assignee_agent ?? 'you')} onValueChange={v => patch({ assignee: v === 'you' ? null : Number(v) })} disabled={issue.scheduled_for != null}><SelectTrigger className="h-8 w-44" aria-label="Assignee"><SelectValue /></SelectTrigger>
          <SelectContent><SelectItem value="you">You</SelectItem>{agents.map(a => <SelectItem key={a.id} value={String(a.id)} disabled={a.available === false}>{a.name}{a.available === false ? ' (unavailable)' : ''}</SelectItem>)}</SelectContent></Select>
        <Select value={issue.priority} onValueChange={v => patch({ priority: v })}><SelectTrigger className="h-8 w-32" aria-label="Priority"><SelectValue /></SelectTrigger>
          <SelectContent>{PRIORITY.map(p => <SelectItem key={p} value={p}>{p}</SelectItem>)}</SelectContent></Select>
        <Select value={issue.project_id === null ? 'none' : String(issue.project_id)} onValueChange={v => patch({ project_id: v === 'none' ? null : Number(v) })} disabled={running || issue.scheduled_for != null}>
          <SelectTrigger className="h-8 w-44" aria-label="Project"><SelectValue /></SelectTrigger>
          <SelectContent><SelectItem value="none">No project</SelectItem>{projects.map(p => <SelectItem key={p.id} value={String(p.id)}>{p.name}</SelectItem>)}</SelectContent>
        </Select>
        {agent && issue.assignee_agent !== null && <Button size="sm" disabled={busy || running} onClick={() => act(() => api(`/issues/${id}/run`, 'POST'))}><Play className="size-4" />Run</Button>}
        {issue.scheduled_for != null ? (
          <span className="flex items-center gap-2 text-xs text-muted-foreground">Scheduled for {fmt(issue.scheduled_for)}<Button size="sm" variant="ghost" disabled={busy} onClick={cancelScheduled}>Cancel</Button></span>
        ) : agent && issue.assignee_agent !== null ? (
          <Button size="sm" variant="outline" disabled={busy || running} onClick={() => { setRunLater(v => !v); if (!wake) setWake(defaultWake()) }}>Run later…</Button>
        ) : null}
        {runLater && issue.scheduled_for == null && (
          <span className="flex items-center gap-1.5"><Input type="datetime-local" aria-label="Run at" className="h-8 w-48" value={wake} onChange={e => setWake(e.target.value)} /><Button size="sm" disabled={busy} onClick={schedule}>Schedule</Button></span>
        )}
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
