import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { Plus, Search } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Switch } from '@/components/ui/switch'
import { toast } from 'sonner'
import { Textarea } from '@/components/ui/textarea'
import { api, type Agent, type Autopilot, type Label, type Project, type Runtimes, type Skill, type Theme, type Tool } from '../api'
import { useTheme, setTheme } from '../theme'
import { ACTIONS, DEFAULTS, fromEvent, label, setBinding, setCapturing, setSingleKeys, text, useShortcuts, resetAll, resetBinding, type ActionId } from '../shortcuts'
import type { PageProps } from '../App'
import type { Catalog } from '../model-picker'
import { appName, Column, Header, ListItem } from '../shell'
import { Act, Dot, Kbd, Section, Segmented, useFetch, useOnline } from '../ui'

const SECTIONS = [['general', 'General'], ['appearance', 'Appearance'], ['runtimes', 'Runtimes'], ['schedules', 'Schedules'], ['accounts', 'Accounts and permissions'], ['goals', 'Goals and memory'], ['labels', 'Labels'], ['skills', 'Skills'], ['shortcuts', 'Shortcuts']] as const

export default function Settings({ tick, param, status }: PageProps) {
  const sec = SECTIONS.find(([id]) => id === param)?.[0] ?? 'general'
  return (
    <>
      <Column title="Settings" width="w-[260px]">
        <nav aria-label="Settings sections">{SECTIONS.map(([id, label]) => <ListItem key={id} href={`#/settings/${id}`} selected={sec === id} title={label} />)}</nav>
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Settings" title={SECTIONS.find(([id]) => id === sec)![1]} />
        <div className="flex-1 overflow-auto"><div className="mx-auto max-w-3xl px-6 py-6">
          {sec === 'general' && <General tick={tick} />}
          {sec === 'schedules' && <Schedules tick={tick} topics={status?.topics ?? []} />}
          {sec === 'runtimes' && <RuntimesPanel />}
          {sec === 'appearance' && <Appearance />}
          {sec === 'accounts' && <Accounts tick={tick} />}
          {sec === 'goals' && <Files />}
          {sec === 'labels' && <Labels />}
          {sec === 'skills' && <Skills />}
          {sec === 'shortcuts' && <Shortcuts />}
        </div></div>
      </section>
    </>
  )
}

const H2 = ({ children, lead }: { children: ReactNode; lead: string }) => <><h2 className="mt-2 text-lg font-semibold tracking-tight">{children}</h2><p className="mb-4 text-sm text-muted-foreground">{lead}</p></>
const Row = ({ q, hint, children }: { q: string; hint?: string; children: ReactNode }) => (
  <div className="flex items-center gap-4 border-b py-3"><div className="min-w-0 flex-1"><div className="text-sm font-medium">{q}</div>{hint && <div className="text-[13px] text-muted-foreground">{hint}</div>}</div>{children}</div>
)

const GENERAL: [string, string, string][] = [
  ['weekly_threshold', 'Pause background work below this much weekly usage left', 'Percent. Your own tasks and chat keep working.'],
  ['daily_auto_budget', 'Background runs per day, at most', 'Stops the system from spending your week in one day.'],
  ['inbox_cap', 'Stop new background work when this many results wait for you', 'So results never pile up unread.'],
  ['brief_hour', 'Daily brief hour', 'Local time, 0 to 23.'],
  ['post_late_hours', 'Publish a post late after sleep, up to this many hours', 'Later than that, the post is marked missed.'],
  ['studio_timeout', 'Studio time limit, in minutes', 'A run that hits it keeps the files it had already finished (15 to 240).'],
  ['model', 'Model for background jobs', 'Claude or OpenCode. Chat picks its own model each message.'],
  ['projects_root', 'Folder with your git repositories', 'Leave empty for ~/Projects.'],
  ['runs_per_issue_day', 'Agent runs per issue per day', 'A rolling 24 hours. 1 to 30; stops one issue from looping.'],
  ['runs_per_agent_day', 'Agent runs per agent per day', 'A rolling 24 hours. 1 to 200; protects your weekly limit.'],
]

function ModelSelect({ value, onChange, tick }: { value: string; onChange: (v: string) => void; tick: number }) {
  const f = useFetch<Catalog>('/models', tick)
  const models = f.data?.models ?? []
  const providers = [...new Set(models.filter(m => m.engine === 'opencode').map(m => m.provider))]
  if (!models.length) return <Input className="w-64" aria-label="Model for background jobs" value={value} onChange={e => onChange(e.target.value)} />
  return (
    <select className="h-9 w-64 rounded-md border bg-background px-2 text-sm text-foreground" aria-label="Model for background jobs" value={value} onChange={e => onChange(e.target.value)}>
      {!models.some(m => m.id === value) && <option value={value}>{value || 'Pick a model'}</option>}
      <optgroup label="Claude">{models.filter(m => m.engine === 'claude').map(m => <option key={m.id} value={m.id}>{m.name}</option>)}</optgroup>
      {providers.map(p => <optgroup key={p} label={p}>{models.filter(m => m.engine === 'opencode' && m.provider === p).map(m => <option key={m.id} value={m.id}>{m.name}</option>)}</optgroup>)}
    </select>
  )
}

function useSettings(tick: number) {
  const f = useFetch<Record<string, string>>('/settings', tick)
  const [edit, setEdit] = useState<Record<string, string>>({})
  const [saved, setSaved] = useState(false)
  const value = (k: string) => edit[k] ?? f.data?.[k] ?? ''
  const save = () => api('/settings', 'PUT', edit).then(() => { setEdit({}); setSaved(true); f.reload() })
  const change = (k: string, v: string) => { setEdit(e => ({ ...e, [k]: v })); setSaved(false) }
  const state = Object.keys(edit).length > 0 ? 'Unsaved changes' : saved ? 'Saved.' : ''
  return { f, edit, change, value, save, state }
}

function General({ tick }: { tick: number }) {
  const s = useSettings(tick)
  return (
    <>
      <H2 lead="Limits that keep background work in check, and how the app behaves.">General</H2>
      <Section f={s.f}>{() => <>
        {GENERAL.map(([k, q, hint]) => <Row key={k} q={q} hint={hint}>
          {k === 'model' ? <ModelSelect value={s.value(k)} onChange={v => s.change(k, v)} tick={tick} /> : <Input className={k === 'projects_root' ? 'w-64' : 'w-28'} aria-label={q} value={s.value(k)} onChange={e => s.change(k, e.target.value)} />}
        </Row>)}
        <Row q="Single-key shortcuts" hint="Turn them off, and rebind anything, in Shortcuts.">
          <a className="text-sm underline" href="#/settings/shortcuts">Open Shortcuts</a>
        </Row>
        <div className="flex items-center gap-3 pt-4"><Act variant="default" onRun={s.save}>Save changes</Act><span className="text-sm text-muted-foreground" role="status">{s.state}</span></div>
      </>}</Section>
    </>
  )
}

const CADENCE: [string, string, string][] = [
  ['brief', 'Daily brief', 'Executive. 1 is on, 0 is off.'], ['weekly_review', 'Weekly review', 'Executive'], ['eng_review', 'Engineering review of your busiest repo', 'Engineering'],
  ['drafts', 'Post drafts', 'Personal brand, only when you committed something'], ['github_profile', 'GitHub profile review', 'Personal brand, needs GitHub connected'],
  ['career', 'Career review', 'Career'], ['ideas', 'New ideas', 'Innovation'], ['research', 'Research, each topic', 'Business and growth'],
]

function Schedules({ tick, topics }: { tick: number; topics: { name: string; paused: boolean }[] }) {
  const aps = useFetch<Autopilot[]>('/autopilots', tick)
  const agents = useFetch<Agent[]>('/agents', tick)
  const projects = useFetch<Project[]>('/projects', tick)
  const [draft, setDraft] = useState<Record<number, { every: string; agent: string; project: string }>>({})
  const [msg, setMsg] = useState('')
  const state = (a: Autopilot) => draft[a.id] ?? { every: String(a.every_days), agent: a.agent_id ? String(a.agent_id) : 'job', project: a.project_id ? String(a.project_id) : 'none' }
  const change = (id: number, patch: Partial<{ every: string; agent: string; project: string }>) => setDraft(d => ({ ...d, [id]: { ...state(aps.data!.find(x => x.id === id)!), ...patch } }))
  const save = (a: Autopilot) => {
    const v = state(a)
    return api(`/autopilots/${a.id}`, 'PUT', { every_days: Number(v.every) || 0, agent_id: v.agent === 'job' ? null : Number(v.agent), project_id: v.project === 'none' ? null : Number(v.project) })
  }
  const label = (k: string) => CADENCE.find(([kind]) => kind === k)?.[1] ?? k
  return (
    <>
      <H2 lead="How often each department works, in days. 0 turns it off. An autopilot pauses itself after 5 failed runs in a row; turn it back on here.">Schedules</H2>
      <Section f={aps}>{() => <>
        {(aps.data ?? []).map(a => {
          const v = state(a)
          return (
            <Row key={a.id} q={label(a.kind)} hint={a.enabled === 0 ? `Paused: ${a.paused_reason ?? 'off'}` : `Due ${new Date(a.next_at * 1000).toLocaleString()}`}>
              <Input className="w-20" aria-label={`${label(a.kind)}, every how many days`} value={v.every} onChange={e => change(a.id, { every: e.target.value })} />
              <select className="h-9 w-44 rounded-md border bg-background px-2 text-sm text-foreground" aria-label={`${label(a.kind)}, agent`} value={v.agent} onChange={e => change(a.id, { agent: e.target.value })}>
                <option value="job">The usual job</option>
                {(agents.data ?? []).map(ag => <option key={ag.id} value={String(ag.id)}>{ag.name}</option>)}
              </select>
              {a.kind === 'eng_review' && <select className="h-9 w-44 rounded-md border bg-background px-2 text-sm text-foreground" aria-label={`${label(a.kind)}, project`} value={v.project} onChange={e => change(a.id, { project: e.target.value })} title="Review a project's mirror instead of your busiest repo (needs an agent)">
                <option value="none">Busiest repo</option>
                {(projects.data ?? []).map(p => <option key={p.id} value={String(p.id)}>{p.name}</option>)}
              </select>}
              <Act variant="ghost" onRun={() => save(a).then(() => { setMsg('Saved.'); return api<{ job_id: number }>(`/run/${a.kind}`, 'POST') }).then(r => toast(`${label(a.kind)} queued`, { description: 'It starts as soon as nothing else is running.', action: { label: 'Open job', onClick: () => { location.hash = `/jobs/${r.job_id}` } } }))} title="Save, then queue it now">Run now</Act>
              {a.enabled === 0 && <Act onRun={() => api(`/autopilots/${a.id}/resume`, 'POST').then(() => { setMsg('Turned back on.'); aps.reload?.() })}>Turn it back on</Act>}
            </Row>
          )
        })}
        <div className="flex items-center gap-3 pt-4"><Act variant="default" onRun={() => Promise.all((aps.data ?? []).map(save)).then(() => setMsg('Saved.'))}>Save schedules</Act><span className="text-sm text-muted-foreground" role="status">{msg}</span></div>
      </>}</Section>
      <div className="mt-10"><H2 lead="Edit them under “Research topics” in your goals. A topic pauses after three “not useful” answers in a row.">Research topics</H2></div>
      {topics.length === 0 && <p className="text-sm text-muted-foreground">No topics yet. <a className="underline" href="#/settings/goals">Add some to your goals.</a></p>}
      {topics.map(t => <Row key={t.name} q={t.name} hint={t.paused ? 'Paused' : 'Active'}>{t.paused && <Act onRun={() => api('/topics/unpause', 'POST', { name: t.name })}>Unpause</Act>}</Row>)}
    </>
  )
}

function Accounts({ tick }: { tick: number }) {
  const online = useOnline()
  const [conns, setConns] = useState<Record<string, { connected: boolean }> | null>(null)
  const [msg, setMsg] = useState<string | null>(null)
  const [other, setOther] = useState('')
  const [filter, setFilter] = useState('')
  const tools = useFetch<Tool[]>('/tools', tick)
  const load = useCallback((announce = false) => { setConns(null); setMsg(null); api<Record<string, { connected: boolean }>>('/connections').then(c => { setConns(c); if (announce) setMsg(`Checked just now: ${Object.values(c).filter(v => v.connected).length} connected.`) }, e => setMsg(String(e.message))) }, [])
  useEffect(() => load(), [load])
  const connect = (t: string) => {
    // Open the tab inside the click, or popup blockers stop it; fill in the sign-in URL when it arrives.
    const tab = window.open('', '_blank')
    if (tab) tab.opener = null
    return api<{ redirect_url: string }>(`/connections/${encodeURIComponent(t)}/link`, 'POST').then(
      r => { if (tab) tab.location.href = r.redirect_url; setMsg(tab ? `Finish connecting ${appName(t)} in the new tab, then press Check again.` : `Open this link to connect ${appName(t)}: ${r.redirect_url}`) },
      e => { tab?.close(); throw new Error(/redirect_url|No active connection|auth config/i.test(String(e.message)) ? `Composio couldn't start a sign-in for ${appName(t)}. Check that the Composio CLI is logged in (run composio login), then try again.` : String(e.message)) },
    )
  }
  const shown = (tools.data ?? []).filter(t => t.read_only && `${t.slug} ${t.name} ${t.toolkit}`.toLowerCase().includes(filter.toLowerCase()))
  return (
    <>
      <H2 lead="Connected through your Composio login. Personal OS reads from them, and posts only what you approve.">Accounts</H2>
      {!conns && !msg && <p className="text-sm text-muted-foreground">Checking connections…</p>}
      {conns && Object.entries(conns).map(([t, v]) => (
        <Row key={t} q={appName(t)}>{v.connected ? <span className="flex items-center gap-2 text-sm text-muted-foreground"><Dot tone="ok" />Connected</span> : <Act onRun={() => connect(t)}>Connect</Act>}</Row>))}
      <div className="flex items-center gap-2 py-3">
        <label className="flex h-9 flex-1 items-center gap-2 rounded-md border px-3 text-muted-foreground focus-within:border-ring"><Plus className="size-4" /><input className="flex-1 bg-transparent text-sm text-foreground outline-none placeholder:text-faint" value={other} onChange={e => setOther(e.target.value.toLowerCase().trim())} placeholder="Connect another app, for example notion or slack" aria-label="App to connect" /></label>
        <Act onRun={() => connect(other)}>Connect</Act><Button variant="ghost" size="sm" onClick={() => load(true)}>Check again</Button>
      </div>
      {msg && <p className="text-sm text-muted-foreground" role="status">{msg}</p>}
      <div className="mt-10"><H2 lead="Every action starts blocked. Only actions Composio marks read-only can be allowed, and each read still needs your click in the chat. Posting stays on the Posts flow.">What the chat may read</H2></div>
      <div className="flex items-center gap-2 pb-2">
        <label className="flex h-9 flex-1 items-center gap-2 rounded-md border px-3 text-muted-foreground focus-within:border-ring"><Search className="size-4" /><input className="flex-1 bg-transparent text-sm text-foreground outline-none placeholder:text-faint" value={filter} onChange={e => setFilter(e.target.value)} placeholder="Filter actions" aria-label="Filter actions" /></label>
        <Act onRun={() => api<{ count: number }>('/tools/refresh', 'POST').then(r => { setMsg(`${r.count} actions loaded.`); tools.reload() })}>Refresh actions</Act>
      </div>
      <Section f={tools}>{() => shown.length === 0
        ? <p className="text-sm text-muted-foreground">No read-only actions loaded yet. Connect an app, then press Refresh actions.</p>
        : shown.slice(0, 300).map(t => (
          <Row key={t.slug} q={t.name} hint={`${appName(t.toolkit)}, read-only. ${t.description.slice(0, 120)}`}>
            <div className="inline-flex gap-1 rounded-lg bg-muted p-1" role="group" aria-label={`Permission for ${t.name}`}>
              {(['blocked', 'allowed'] as const).map(p => <Button key={p} size="sm" variant={t.perm === p ? 'default' : 'ghost'} aria-pressed={t.perm === p} disabled={!online} onClick={() => api(`/tools/${t.slug}`, 'PUT', { perm: p }).then(tools.reload, e => setMsg(String(e.message)))}>{p === 'blocked' ? 'Blocked' : 'Ask me each time'}</Button>)}
            </div>
          </Row>))}</Section>
    </>
  )
}

function Files() {
  const online = useOnline()
  const [name, setName] = useState<'goals' | 'memory'>('goals')
  const [text, setText] = useState<string | null>(null)
  const [orig, setOrig] = useState('')
  const [path, setPath] = useState('')
  const [msg, setMsg] = useState<string | null>(null)
  useEffect(() => { setText(null); api<{ text: string; path: string }>(`/files/${name}`).then(g => { setText(g.text); setOrig(g.text); setPath(g.path) }, e => setMsg(String(e.message))) }, [name])
  const dirty = text !== null && text !== orig
  const switchTo = (n: 'goals' | 'memory') => { if (!dirty || confirm('Discard your unsaved changes?')) setName(n) }
  return (
    <>
      <H2 lead={name === 'goals' ? 'Private jobs read all of it. Web jobs (research, ideas, your tasks) only see “Public profile” and “Research topics”.' : 'Facts, decisions, business notes and accomplishments. Private jobs read it; web jobs never do.'}>Goals and memory</H2>
      <Segmented label="File" className="mb-3 w-fit" value={name} onChange={switchTo} options={[['goals', 'goals.md'], ['memory', 'memory.md']]} />
      {text === null ? <p className="text-sm text-muted-foreground">Loading…</p> : <Textarea className="font-mono text-[13.5px] leading-6" rows={22} value={text} onChange={e => { setText(e.target.value); setMsg(null) }} aria-label={`${name}.md`} />}
      <div className="flex items-center gap-3 pt-3">
        <Act variant="default" onRun={() => api(`/files/${name}`, 'PUT', { text }).then(() => { setOrig(text ?? ''); setMsg('Saved.') })}>Save {name}.md</Act>
        <span className="text-sm text-muted-foreground">{dirty ? 'Unsaved changes' : msg ?? `Saved at ${path}`}</span>
        {!online && <span className="text-sm text-bad">The daemon is unreachable.</span>}
      </div>
    </>
  )
}

const LABEL_COLORS = ['gray', 'red', 'orange', 'yellow', 'green', 'blue', 'purple', 'pink']

function Labels() {
  const f = useFetch<Label[]>('/labels', 0)
  const [name, setName] = useState('')
  const [msg, setMsg] = useState('')
  const create = () => api<{ id: number }>('/labels', 'POST', { name }).then(() => { setName(''); setMsg('Added.'); f.reload?.() }, e => setMsg(e.message))
  const rename = (l: Label) => { const n = prompt('Label name', l.name); if (n?.trim()) api(`/labels/${l.id}`, 'PUT', { name: n.trim() }).then(() => f.reload?.(), e => setMsg(e.message)) }
  const recolour = (l: Label, color: string) => api(`/labels/${l.id}`, 'PUT', { color }).then(() => f.reload?.(), e => setMsg(e.message))
  const del = (l: Label) => { if (confirm(`Delete the label ${l.name}? Issues keep everything else.`)) api(`/labels/${l.id}/delete`, 'POST').then(() => f.reload?.(), e => setMsg(e.message)) }
  return <>
    <H2 lead="Tags on issues, for filters and saved views. Deleting a label never deletes an issue.">Labels</H2>
    <Section f={f}>{() => <>
      {(f.data ?? []).length === 0 && <p className="text-sm text-muted-foreground">No labels yet.</p>}
      {(f.data ?? []).map(l => (
        <Row key={l.id} q={l.name} hint={`${l.open_issues ?? 0} open issue${l.open_issues === 1 ? '' : 's'}`}>
          <select aria-label={`Colour of ${l.name}`} className="h-9 rounded-md border bg-background px-2 text-sm" value={l.color} onChange={e => recolour(l, e.target.value)}>
            {LABEL_COLORS.map(c => <option key={c} value={c}>{c}</option>)}
          </select>
          <Act onRun={async () => rename(l)}>Rename</Act>
          <Act onRun={async () => del(l)}>Delete</Act>
        </Row>
      ))}
      <div className="flex items-center gap-2 pt-3">
        <Input aria-label="New label" placeholder="New label…" value={name} onChange={e => setName(e.target.value)} className="h-9 w-56" />
        <Act variant="default" onRun={async () => create()}>Add</Act>
        <span className="text-sm text-muted-foreground" role="status">{msg}</span>
      </div>
    </>}</Section>
  </>
}

/** v5 shortcuts: the toggle, the table and the modal capture (spec `v5-shortcuts.md`). */
function Shortcuts() {
  const sc = useShortcuts()
  const [editing, setEditing] = useState<ActionId | null>(null)
  const [err, setErr] = useState('')
  const [first, setFirst] = useState<string | null>(null)
  const timer = useRef<number | null>(null)
  const editedItems = ACTIONS.filter(a => a.scope === 'item' && sc.bindings[a.id] !== DEFAULTS[a.id])

  const close = () => {
    if (timer.current) window.clearTimeout(timer.current)
    timer.current = null
    setFirst(null)
    setEditing(null)
    setErr('')
    setCapturing(false)
  }
  const open = (id: ActionId) => { setErr(''); setFirst(null); setEditing(id); setCapturing(true) }

  useEffect(() => {
    if (!editing) return
    const save = (binding: string) => {
      const e = setBinding(editing, binding)
      if (e) { setErr(e); return }
      close()
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return
      e.preventDefault()
      e.stopImmediatePropagation()
      if (e.key === 'Escape' || e.key === 'Tab' || e.key === 'Enter') { close(); return }
      const p = fromEvent(e)
      if (!p) { setErr('That key cannot be used; try a letter, two keys, or Ctrl/Cmd + a letter.'); return }
      if (p.kind === 'chord') { save(text(p)); return }
      if (p.kind !== 'key') return
      if (first === null) {
        setFirst(p.key)
        setErr('')
        timer.current = window.setTimeout(() => setFirst(f => { if (f !== null) save(f); return null }), 1000)
        return
      }
      if (timer.current) window.clearTimeout(timer.current)
      timer.current = null
      save(`${first} ${p.key}`)
    }
    addEventListener('keydown', onKey, true)
    return () => removeEventListener('keydown', onKey, true)
  }, [editing, first])

  // Leaving the page must not leave the dispatcher suspended.
  useEffect(() => () => { setCapturing(false) }, [])

  const resetOne = (id: ActionId) => { resetBinding(id); toast('Reset to the default.') }
  const resetEverything = () => {
    const changed = editedItems.map(a => `\n- ${a.label}: ${label(sc.bindings[a.id])} → ${label(DEFAULTS[a.id])}`).join('')
    if (confirm(`Reset every shortcut to its default?${changed ? `\n${changed}` : ''}`)) { resetAll(); toast('Every shortcut is back to its default.') }
  }

  return <>
    <H2 lead="Every shortcut in one place. Changes apply at once and are stored in this browser.">Shortcuts</H2>
    <Row q="Single-key shortcuts" hint="Keys like A, R and G then W. Turn off if they get in your way; arrows and Esc keep working.">
      <Switch aria-label="Single-key shortcuts" checked={sc.singleKeys} onCheckedChange={v => setSingleKeys(v)} />
    </Row>
    {editedItems.length > 0 && <p className="mt-3 text-sm text-needs">Accept, edit, reject, useful or not useful uses a custom key: {editedItems.map(a => `${a.label} ${label(sc.bindings[a.id])}`).join(', ')}.</p>}
    <div className="mt-4 divide-y">
      {ACTIONS.map(a => (
        <div key={a.id} className="flex items-center gap-3 py-3">
          <div className="min-w-0 flex-1"><div className="text-sm font-medium">{a.label}</div><div className="text-[13px] text-muted-foreground">{a.desc}{a.scope !== 'global' ? ` · ${a.scope === 'work' ? 'on Work' : 'with an item selected'}` : ''}</div></div>
          <Kbd k={label(sc.bindings[a.id])} />
          <Button variant="outline" size="sm" aria-label={`Change ${a.label}`} onClick={() => open(a.id)}>Change</Button>
          <Button variant="ghost" size="sm" aria-label={`Reset ${a.label}`} onClick={() => resetOne(a.id)}>Reset</Button>
        </div>
      ))}
    </div>
    <div className="flex items-center gap-3 pt-4"><Button variant="outline" onClick={resetEverything}>Reset all</Button><span className="text-sm text-muted-foreground">Fixed: arrow keys and Esc.</span></div>
    {editing && (
      <div role="dialog" aria-modal="true" aria-label={`Change ${ACTIONS.find(a => a.id === editing)?.label}`} className="fixed inset-0 z-50 grid place-items-center bg-black/40 p-4">
        <div className="w-full max-w-md rounded-2xl border bg-card p-5 shadow-xl">
          <h2 className="text-lg font-semibold">Change {ACTIONS.find(a => a.id === editing)?.label}</h2>
          <p className="mt-1 text-sm text-muted-foreground">Press the new key{first ? ` — now press the second key after ${first.toUpperCase()}` : ', or two keys in a row'}.</p>
          <p className="mt-3 font-mono text-2xl" aria-live="polite">{first ? `${first.toUpperCase()} then …` : 'Listening…'}</p>
          {err && <p role="alert" className="mt-2 text-sm text-bad">{err}</p>}
          <div className="mt-4 flex gap-2"><Button variant="outline" size="sm" onClick={close}>Cancel (Esc)</Button></div>
        </div>
      </div>
    )}
  </>
}

/** Read-only engine/sandbox diagnostics. Check again runs the real probes once. */
function RuntimesPanel() {
  const f = useFetch<Runtimes>('/runtimes', 0)
  const [busy, setBusy] = useState(false)
  const recheck = () => { setBusy(true); api('/runtimes/recheck', 'POST').then(() => f.reload?.()).catch(e => toast.error('Check failed', { description: String(e.message ?? e) })).finally(() => setBusy(false)) }
  const ver = (r?: { ok: boolean | null; version: string | null; error: string | null }) => !r ? 'not configured' : r.ok === null ? 'not checked' : r.ok ? r.version : `unavailable: ${r.error}`
  return <>
    <H2 lead="What the daemon can run right now. Check again starts the engines once (a few seconds) and runs a sandbox smoke test.">Runtimes</H2>
    <Section f={f}>{() => <>
      <Row q="Claude Code" hint={f.data!.claude.bin}><span className="text-sm tabular-nums">{ver(f.data!.claude.result)}</span></Row>
      <Row q="OpenCode" hint={f.data!.opencode?.bin ?? 'not configured'}><span className="text-sm tabular-nums">{f.data!.opencode ? ver(f.data!.opencode.result) : 'not configured'}</span></Row>
      <Row q="Models" hint={f.data!.models.probed_at === null ? 'not probed yet' : `probed ${f.data!.models.probed_at}s ago`}><span className="text-sm">{f.data!.models.count === null ? 'not probed' : `${f.data!.models.count} models · ${Object.entries(f.data!.models.engines ?? {}).map(([k, v]) => `${k} ${v}`).join(', ')}`}</span></Row>
      <Row q="Sandbox" hint={`enabled: ${f.data!.sandbox.enabled ? 'yes' : 'no'}`}><span className="text-sm">{f.data!.sandbox.probe.probe === 'ok' ? 'bwrap runs with namespaces' : f.data!.sandbox.probe.probe === 'failed' ? 'bwrap failed' : 'not checked'}{f.data!.sandbox.canary.reason ? ` · last canary: ${f.data!.sandbox.canary.reason}` : ''}</span></Row>
      <Row q="bwrap / socat" hint="the paths the sandbox uses"><span className="text-sm">{f.data!.sandbox.probe.bwrap ? `${f.data!.sandbox.probe.bwrap.path} ${f.data!.sandbox.probe.bwrap.exists ? 'present' : 'missing'}` : '—'} · {f.data!.sandbox.probe.socat ? `${f.data!.sandbox.probe.socat.path} ${f.data!.sandbox.probe.socat.exists ? 'present' : 'missing'}` : '—'}</span></Row>
      <Row q="Data folder" hint={f.data!.data.dir}><span className="text-sm">{f.data!.data.free_bytes === null ? 'free space unknown' : `${(f.data!.data.free_bytes / 1e9).toFixed(1)} GB free`}</span></Row>
      <div className="flex items-center gap-3 pt-4"><Act variant="default" onRun={async () => recheck()}>Check again</Act>{busy && <span className="text-sm text-muted-foreground">Checking…</span>}<span className="text-sm text-muted-foreground">{f.data!.checked_at ? `Checked ${new Date(f.data!.checked_at * 1000).toLocaleTimeString()}` : 'Not checked yet.'}</span></div>
      <p className="pt-3 text-xs text-muted-foreground">The automatic sandbox canary is set by a run; this page's smoke test only proves bwrap works here.</p>
    </>}</Section>
  </>
}

/** Skills are instructions an agent follows with its tools; they are not executed as programs. */
function Skills() {
  const f = useFetch<Skill[]>('/skills', 0)
  const [name, setName] = useState('')
  const [slug, setSlug] = useState('')
  const [desc, setDesc] = useState('')
  const [instructions, setInstructions] = useState('')
  const [path, setPath] = useState('')
  const [slug2, setSlug2] = useState('')
  const [msg, setMsg] = useState('')
  const refresh = () => f.reload?.()
  const create = () => api('/skills', 'POST', { slug, name, description: desc, instructions })
    .then(() => { setMsg('Created, enabled.'); setName(''); setSlug(''); setDesc(''); setInstructions(''); refresh() }, e => setMsg(e.message))
  const imp = () => api('/skills/import', 'POST', { path, slug: slug2 })
    .then(() => { setMsg('Imported, disabled until you turn it on.'); setPath(''); setSlug2(''); refresh() }, e => setMsg(e.message))
  const del = (s: Skill) => { if (confirm(`Delete the skill ${s.title}?`)) api(`/skills/${s.slug}/delete`, 'POST').then(refresh, e => setMsg(e.message)) }
  return <>
    <H2 lead="Instructions an agent follows when it uses the skill (with its own tools). Create one here, or import a folder that has a SKILL.md; an import lands disabled.">Skills</H2>
    <Section f={f}>{() => <>
      {(f.data ?? []).length === 0 && <p className="text-sm text-muted-foreground">No skills installed yet.</p>}
      {(f.data ?? []).map(s => (
        <Row key={s.slug} q={s.title} hint={`${s.slug}${s.note ? ` · ${s.note}` : ''} · ${s.files} file${s.files === 1 ? '' : 's'}, ${Math.max(1, Math.round(s.size / 1024))} KB`}>
          <Switch aria-label={`Enable ${s.title}`} checked={s.enabled} onCheckedChange={v => api(`/skills/${s.slug}`, 'PUT', { enabled: v }).then(refresh, e => setMsg(e.message))} />
          <Button variant="ghost" size="sm" onClick={() => del(s)}>Delete</Button>
        </Row>
      ))}
      <div className="mt-5 grid gap-3 rounded-xl border p-4">
        <h3 className="text-sm font-semibold">New skill</h3>
        <div className="grid grid-cols-2 gap-2">
          <Input aria-label="Skill name" placeholder="Name" value={name} onChange={e => { setName(e.target.value); if (!slug) setSlug(e.target.value.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 32)) }} />
          <Input aria-label="Skill slug" placeholder="slug" value={slug} onChange={e => setSlug(e.target.value)} />
        </div>
        <Input aria-label="Skill description" placeholder="One line: when to use it" value={desc} onChange={e => setDesc(e.target.value)} />
        <Textarea aria-label="Skill instructions" rows={5} placeholder="The steps the agent follows." value={instructions} onChange={e => setInstructions(e.target.value)} />
        <div><Act variant="default" onRun={async () => create()}>Create skill</Act></div>
      </div>
      <div className="mt-4 grid gap-3 rounded-xl border p-4">
        <h3 className="text-sm font-semibold">Import from a folder</h3>
        <p className="text-xs text-muted-foreground">The folder must contain a SKILL.md. Links are skipped; at most 100 files / 2 MB. It is copied into the app's data folder and starts disabled.</p>
        <div className="grid grid-cols-[1fr_160px] gap-2">
          <Input aria-label="Skill folder path" placeholder="/home/you/skills/my-skill" value={path} onChange={e => setPath(e.target.value)} />
          <Input aria-label="Imported slug" placeholder="slug" value={slug2} onChange={e => setSlug2(e.target.value)} />
        </div>
        <div><Act onRun={async () => imp()}>Import</Act></div>
      </div>
      <p className="pt-3 text-sm text-muted-foreground" role="status">{msg}</p>
    </>}</Section>
  </>
}

/** System / Light / Dark plus imported CSS. A theme is trusted UI code; import only what you read. */
function Appearance() {
  const choice = useTheme()
  const themes = useFetch<Theme[]>('/themes', 0)
  const [name, setName] = useState('')
  const [css, setCss] = useState(':root {\n  --background: #001122;\n  --foreground: #ffffff;\n}\n')
  const [msg, setMsg] = useState('')
  const pick = (slug: string) => { setTheme(slug); setMsg(`Applied ${slug}.`) }
  const imp = () => api<{ slug: string; name: string; contrast: number }>('/themes', 'POST', { name, css })
    .then(t => { setTheme(t.slug); setMsg(`Imported ${t.name} (${t.contrast.toFixed(1)}:1) and applied it.`); setName(''); themes.reload?.() }, e => setMsg(e.message))
  const del = (t: Theme) => { if (confirm(`Delete the theme ${t.name}?`)) api(`/themes/${t.slug}/delete`, 'POST').then(() => { if (choice === t.slug) setTheme('system'); themes.reload?.() }, e => setMsg(e.message)) }
  const file = (f: File | undefined) => { if (f) void f.text().then(setCss) }
  return <>
    <H2 lead="How the dashboard looks. A theme only restyles; importing one is trusting its CSS. The three built-ins follow your system setting when asked.">Appearance</H2>
    <div className="flex flex-wrap gap-2">
      {(themes.data ?? []).filter(t => ['system', 'light', 'dark'].includes(t.slug)).map(t => (
        <Button key={t.slug} variant={choice === t.slug ? 'default' : 'outline'} onClick={() => pick(t.slug)}>{t.name}</Button>
      ))}
    </div>
    <h3 className="mt-5 text-sm font-semibold">Imported</h3>
    {(themes.data ?? []).filter(t => !['system', 'light', 'dark'].includes(t.slug)).length === 0 && <p className="text-sm text-muted-foreground">None yet.</p>}
    <div className="mt-2 divide-y">
      {(themes.data ?? []).filter(t => !['system', 'light', 'dark'].includes(t.slug)).map(t => (
        <Row key={t.slug} q={t.name} hint={`${t.slug} · ${t.contrast.toFixed(1)}:1 contrast`}>
          <Button variant={choice === t.slug ? 'default' : 'outline'} size="sm" onClick={() => pick(t.slug)}>{choice === t.slug ? 'Applied' : 'Apply'}</Button>
          <Button variant="ghost" size="sm" onClick={() => del(t)}>Delete</Button>
        </Row>
      ))}
    </div>
    <div className="mt-5 grid gap-2 rounded-xl border p-4">
      <h3 className="text-sm font-semibold">Import a theme</h3>
      <p className="text-xs text-muted-foreground">CSS only, up to 100 KB. It must set --background and --foreground on :root (contrast at least 4.5:1). No at-rules, urls or HTML.</p>
      <div className="flex gap-2"><Input aria-label="Theme name" placeholder="Ocean" value={name} onChange={e => setName(e.target.value)} /><input type="file" accept=".css,text/css" aria-label="Theme file" onChange={e => { file(e.target.files?.[0]); e.target.value = '' }} className="text-sm" /></div>
      <Textarea aria-label="Theme CSS" rows={7} value={css} onChange={e => setCss(e.target.value)} className="font-mono text-xs" />
      <div><Act variant="default" onRun={async () => imp()}>Import and apply</Act></div>
    </div>
    <p className="pt-3 text-sm text-muted-foreground" role="status">{msg}</p>
  </>
}
