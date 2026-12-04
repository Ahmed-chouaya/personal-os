import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Bot, FileText, KeyRound, Lightbulb, MessageSquare, Play, Plus, Settings as Cog, Timer, TriangleAlert } from 'lucide-react'
import { CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { api, apiToken, ago, type Action, type Autopilot, type Job, type Proposal, type Status } from './api'
import { rankNeeds, shortcutAllowed, type Need } from './logic'
import { itemKeys, pageActions } from './keys'
import { Assistant, Column, GroupLabel, Header, ListItem, PAGES, Rail, SYSTEM } from './shell'
import { Kbd, Online, useFetch } from './ui'
import { ACTIONS, DEFAULTS, fromEvent, hintFor, label, parse, text, useShortcuts, type ActionId, type ItemAction } from './shortcuts'
import Overview from './pages/Overview'
import Home from './pages/Home'
import Inbox from './pages/Inbox'
import Chat from './pages/Chat'
import Jobs from './pages/Jobs'
import Timeline from './pages/Timeline'
import Opportunities from './pages/Opportunities'
import Settings from './pages/Settings'
import Work from './pages/Work'
import Team from './pages/Team'
import Projects from './pages/Projects'
import Docs from './pages/Docs'
import Analytics from './pages/Analytics'

export type Nav = (path: string) => void
export type RunStep = { id?: string; tool?: string; detail?: string; state?: string }
export interface PageProps {
  tick: number
  nav: Nav
  param: string | null
  status: Status | null
  needs: Need[]
  needsReady: boolean
  assistant: React.ReactNode
  /** Live run steps per job, from the WebSocket (v5 §3). */
  runSteps: Record<number, RunStep[]>
}

function useHash() {
  const read = () => location.hash.replace(/^#\/?/, '') || 'overview'
  const [h, set] = useState(read)
  useEffect(() => { const f = () => set(read()); addEventListener('hashchange', f); return () => removeEventListener('hashchange', f) }, [])
  return h
}

/** Bumps `tick` on every daemon change; tracks whether the daemon is reachable and since when it was lost. */
function useLive() {
  const [tick, setTick] = useState(0)
  const [runSteps, setRunSteps] = useState<Record<number, RunStep[]>>({})
  const [online, setOnline] = useState(true)
  const [lostAt, setLostAt] = useState<number | null>(null)
  useEffect(() => {
    let ws: WebSocket | null = null, timer: number | undefined, stopped = false
    const connect = () => {
      ws = new WebSocket(`ws://${location.host}/api/ws?token=${encodeURIComponent(apiToken())}`)
      ws.onopen = () => { setOnline(true); setLostAt(null); setTick(t => t + 1) }
      ws.onmessage = ev => {
        // v5 §3: a run's steps stream in as {"type":"run","job_id","steps"}; merge by step id.
        try {
          const m = JSON.parse(String(ev.data))
          // A typed change a page can patch (v5 events): it claims the event and no refetch happens.
          if (m?.type === 'change' && typeof m.event === 'string' && m.event !== 'change') {
            const ev = new CustomEvent('pos:event', { detail: m, cancelable: true })
            if (!window.dispatchEvent(ev)) return
          }
          if (m?.type === 'run' && typeof m.job_id === 'number' && Array.isArray(m.steps)) {
            setRunSteps(prev => {
              const cur = prev[m.job_id] ?? []
              const merged = [...cur]
              for (const s of m.steps as RunStep[]) {
                const i = s.id != null ? merged.findIndex(x => x.id === s.id) : -1
                if (i >= 0) merged[i] = { ...merged[i], ...s }
                else merged.push(s)
              }
              return { ...prev, [m.job_id]: merged.slice(-60) }
            })
          }
        } catch { /* not JSON: still a change */ }
        setTick(t => t + 1)
      }
      ws.onclose = () => { setOnline(false); setLostAt(l => l ?? Date.now()); if (!stopped) timer = window.setTimeout(connect, 2000) }
    }
    connect()
    return () => { stopped = true; clearTimeout(timer); ws?.close() }
  }, [])
  return { tick, online, lostAt, runSteps }
}

export default function App() {
  const { tick, online, lostAt, runSteps } = useLive()
  const hash = useHash()
  const [page, param = null] = hash.split('/') as [string, string?]
  const nav = useCallback<Nav>(p => { location.hash = '/' + p }, [])
  const status = useFetch<Status>('/status', tick)
  const pending = useFetch<Proposal[]>('/proposals?state=pending', tick)
  const inbox = useFetch<Job[]>('/inbox', tick)
  const jobs = useFetch<Job[]>('/jobs?limit=200', tick)
  const actions = useFetch<Action[]>('/actions', tick)
  const paused = useFetch<Autopilot[]>('/autopilots?paused=1', tick)
  const [palette, setPalette] = useState<false | 'search' | 'ask'>(false)
  const [sheet, setSheet] = useState(false)
  const sc = useShortcuts()
  const seq = useRef<{ first: string; at: number } | null>(null)

  // One action, one handler; the registry decides which key reaches it.
  const fire = useCallback((id: ActionId) => {
    if (id === 'palette') { setPalette(p => (p ? false : 'search')); return }
    if (id === 'assistant') {
      // The assistant's ask box when it is on screen, otherwise the palette in Ask mode.
      const box = document.querySelector<HTMLElement>('[aria-label="Ask your chief of staff"]')
      if (box && box.offsetParent) box.focus(); else setPalette('ask')
      return
    }
    if (id === 'help') { setSheet(true); return }
    if (id === 'move.down') { dispatchEvent(new CustomEvent('pos:move', { detail: 1 })); return }
    if (id === 'move.up') { dispatchEvent(new CustomEvent('pos:move', { detail: -1 })); return }
    if (id.startsWith('item.')) { itemKeys.current?.map[id as ItemAction]?.(); return }
    if (id === 'work.board') { pageActions.current['work.board']?.(); return }
    const page = ({ 'go.work': 'work', 'go.team': 'team', 'go.projects': 'projects', 'go.chat': 'chat', 'go.review': 'work/inbox', 'go.settings': 'settings', 'go.overview': 'overview', 'go.jobs': 'jobs', 'go.opportunities': 'opportunities' } as Partial<Record<ActionId, string>>)[id]
    if (page) nav(page)
  }, [nav])

  const byBinding = useMemo(() => {
    const m = new Map<string, ActionId>()
    for (const a of ACTIONS) {
      const b = sc.bindings[a.id]
      if (b) m.set(b, a.id)
    }
    return m
  }, [sc.bindings])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // Capture is modal: the Settings listener owns the keyboard until it closes.
      if (sc.capturing || e.repeat) return
      if (e.key === 'Escape') {
        if (!document.querySelector('[role=dialog]')) dispatchEvent(new Event('pos:escape'))
        return
      }
      // Arrows always move (they are fixed), through the typing/dialog guard only.
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        if (shortcutAllowed(e, true)) {
          e.preventDefault()
          dispatchEvent(new CustomEvent('pos:move', { detail: e.key === 'ArrowDown' ? 1 : -1 }))
        }
        return
      }
      const allowed = shortcutAllowed(e, true)
      const p = fromEvent(e)
      // A sequence in progress owns the next key: no fallthrough to a single action.
      if (seq.current && Date.now() - seq.current.at < 1000) {
        const first = seq.current.first
        seq.current = null
        if (p?.kind === 'key' && allowed && sc.singleKeys) {
          const id = byBinding.get(`${first} ${p.key}`)
          if (id) { e.preventDefault(); fire(id) }
        }
        return
      }
      seq.current = null
      if (!p) return
      if (p.kind === 'chord') {
        const id = byBinding.get(text(p))
        const action = id ? ACTIONS.find(a => a.id === id) : undefined
        // Palette and Ask are the only chords that may fire while typing; the rest respect the guard.
        if (id && (action?.typing || allowed)) { e.preventDefault(); fire(id) }
        return
      }
      if (!allowed || !sc.singleKeys || p.kind !== 'key') return
      const id = byBinding.get(text(p))
      if (id) { e.preventDefault(); fire(id); return }
      // Start a two-key sequence when this key is one.
      const starts = [...byBinding.keys()].some(b => {
        const q = parse(b)
        return q?.kind === 'seq' && q.first === p.key
      })
      if (starts) seq.current = { first: p.key, at: Date.now() }
    }
    addEventListener('keydown', onKey)
    return () => removeEventListener('keydown', onKey)
  }, [sc.capturing, sc.singleKeys, byBinding, fire])

  // Same ranking as the Needs you page, so the count, title and announcement always agree with it.
  const needs = rankNeeds(pending.data ?? [], actions.data ?? [], jobs.data ?? [], inbox.data ?? [], paused.data ?? [], Date.now() / 1000)
  // Until every source has answered, the count is unknown: never claim "nothing needs you" early.
  const needsReady = [pending, inbox, jobs, actions, paused].every(f => f.data !== null || f.error !== null)
  const counts = { total: needs.length, decide: needs.filter(n => n.group === 0).length, problems: needs.filter(n => n.group === 1).length, read: needs.filter(n => n.group === 2).length, ready: needsReady }
  const mainRef = useRef<HTMLElement>(null)
  // Moving to another page moves focus there, so Tab starts at the page, not at the rail.
  // A page that focuses its own field (Chat's composer) keeps it.
  useEffect(() => { if (!mainRef.current?.contains(document.activeElement)) mainRef.current?.focus({ preventScroll: true }) }, [page])
  useEffect(() => { document.title = needs.length ? `(${needs.length}) Personal OS` : 'Personal OS' }, [needs.length])
  const assistant = <Assistant tick={tick} status={status.data} needs={counts} nav={nav} />
  const props: PageProps = { tick, nav, param, status: status.data, needs, needsReady, assistant, runSteps }

  return (
    <Online.Provider value={online}>
      <a href="#content" onClick={e => { e.preventDefault(); mainRef.current?.focus() }} className="sr-only focus:not-sr-only focus:fixed focus:top-2 focus:left-2 focus:z-50 focus:rounded-md focus:bg-primary focus:px-3 focus:py-2 focus:text-primary-foreground">Skip to content</a>
      <div className="flex h-full">
        <Rail page={page} needs={needs.length} />
        <main id="content" ref={mainRef} tabIndex={-1} className="flex min-w-0 flex-1 flex-col outline-none">
          {!online && (
            <div role="alert" className="flex items-center gap-2 border-b border-bad/30 bg-bad/10 px-4 py-2 text-sm text-bad">
              <TriangleAlert className="size-4" />The daemon is unreachable since {new Date(lostAt ?? Date.now()).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}. Data shown is from then, and actions are turned off until it's back.
            </div>
          )}
          <div className="flex min-h-0 flex-1">
            {page === 'work' && <Work {...props} />}
            {page === 'team' && <Team {...props} />}
            {page === 'projects' && <Projects {...props} />}
            {page === 'docs' && <Docs {...props} />}
            {page === 'analytics' && <Analytics {...props} />}
            {page === 'help' && <Help nav={nav} />}
            {page === 'overview' && <Overview {...props} />}
            {page === 'home' && <Home {...props} />}
            {page === 'inbox' && <Inbox {...props} />}
            {page === 'chat' && <Chat {...props} />}
            {page === 'jobs' && <Jobs {...props} />}
            {page === 'timeline' && <Timeline {...props} />}
            {page === 'opportunities' && <Opportunities {...props} />}
            {page === 'settings' && <Settings {...props} />}
          </div>
        </main>
      </div>
      <Palette open={!!palette} startInAsk={palette === 'ask'} onOpenChange={o => setPalette(o ? 'search' : false)} tick={tick} nav={nav} />
      <Dialog open={sheet} onOpenChange={setSheet}>
        <DialogContent aria-describedby={undefined}>
          <DialogHeader><DialogTitle>Keyboard shortcuts</DialogTitle><DialogDescription>Defaults, unless you changed them in Settings › Shortcuts. Arrows and Esc are fixed.</DialogDescription></DialogHeader>
          <div className="max-h-[70vh] overflow-auto">
            {ACTIONS.some(a => a.scope === 'item' && sc.bindings[a.id] !== DEFAULTS[a.id]) && (
              <p className="mb-2 text-sm text-needs">Accept, edit, reject, useful or not useful uses a custom key; see Settings › Shortcuts.</p>
            )}
            <dl className="grid grid-cols-[130px_1fr] gap-2 text-sm">
              {ACTIONS.map(a => [<dt key={a.id + 'k'}><Kbd k={label(sc.bindings[a.id])} /></dt>, <dd key={a.id + 'v'}>{a.label} — {a.desc}</dd>])}
              <dt><Kbd k="↑ ↓" /></dt><dd>Move through a list (fixed)</dd>
              <dt><Kbd k="Esc" /></dt><dd>Close or go back (fixed)</dd>
            </dl>
          </div>
        </DialogContent>
      </Dialog>
      <div className="sr-only" aria-live="polite">{needs.length ? `${needs.length} things need you` : 'Nothing needs you'}</div>
    </Online.Provider>
  )
}

/** Help: the old pages live under System (v5 §3). */
function Help({ nav }: { nav: Nav }) {
  const items: [string, string, string][] = [
    ['overview', 'Overview', 'What the system is doing right now'],
    ['home', 'Needs you', 'Proposals, failures and results to score'],
    ['inbox', 'Research inbox', 'Research results waiting for a score'],
    ['jobs', 'Jobs', 'The queue and the history'],
    ['timeline', 'Timeline', 'Everything that happened'],
    ['opportunities', 'Opportunities', 'Ideas being validated'],
    ['settings', 'Settings', 'Limits, schedules, accounts, goals and memory'],
    ['docs', 'Docs', 'The manual, your goals and memory'],
    ['analytics', 'Analytics', 'Finished runs by day, kind and agent'],
  ]
  return (
    <>
      <Column title="Help" width="w-[300px]">
        <GroupLabel>System</GroupLabel>
        {items.map(([id, label, sub]) => <ListItem key={id} title={label} sub={sub} onClick={() => nav(id)} />)}
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Help" title="Help and system" />
        <div className="mx-auto flex max-w-2xl flex-col gap-4 px-6 py-6 text-sm leading-6">
          <p><strong>Work</strong> is where issues live: ask the chat for something, accept its “Create it” card, and the agent assigned to it runs. Comments and files on an issue reach the next run.</p>
          <p><strong>Team</strong> lists the agents. Built-in agents (Chief of staff, Studio) cannot be deleted; everything else you can create, edit and remove.</p>
          <p><strong>Chat</strong> talks to your chief of staff. It has no tools; it proposes issues, research, posts and studio work, and each one runs only when you click it.</p>
          <p>The old pages (Overview, Needs you, Jobs, Timeline, Opportunities, the research inbox) are still here, under System above.</p>
          <p className="text-muted-foreground">Keyboard: every shortcut is on the keyboard sheet (press {hintFor('help')}); change them in Settings › Shortcuts.</p>
        </div>
      </section>
    </>
  )
}

/** Ctrl+K: search pages, jobs, chats and commands. Tab switches the same box to asking the chat. */
function Palette({ open, startInAsk, onOpenChange, tick, nav }: { open: boolean; startInAsk: boolean; onOpenChange: (o: boolean) => void; tick: number; nav: Nav }) {
  const [q, setQ] = useState('')
  const [ask, setAsk] = useState(false)
  const jobs = useFetch<Job[]>(open ? '/jobs?limit=200' : null, tick)
  const threads = useFetch<{ id: number; title: string }[]>(open ? '/threads' : null, tick)
  useEffect(() => { if (!open) { setQ(''); setAsk(false) } else if (startInAsk) setAsk(true) }, [open, startInAsk])
  const go = (p: string) => { nav(p); onOpenChange(false) }
  const sendAsk = () => { if (!q.trim()) return; try { sessionStorage.setItem('pos.ask', q.trim()) } catch { /* ignore */ } go('chat/new') }
  return (
    <CommandDialog open={open} onOpenChange={onOpenChange} title={ask ? 'Ask the chat' : 'Search and commands'} description="Search pages, jobs, chats and commands">
      <div onKeyDownCapture={e => { if (e.key === 'Tab' && !e.shiftKey) { e.preventDefault(); setAsk(a => !a) } else if (ask && e.key === 'Enter') { e.preventDefault(); sendAsk() } }}>
        <CommandInput value={q} onValueChange={setQ} placeholder={ask ? 'Ask the chat. Enter sends.' : 'Search or run a command. Tab asks the chat.'} aria-label={ask ? 'Message for the chat' : 'Search'} />
        {ask ? <p className="px-4 py-6 text-sm text-muted-foreground">Starts a new chat with this message. Each message uses your Claude subscription. Tab goes back to search.</p> : (
          <CommandList>
            <CommandEmpty>Nothing matches. Press Tab to ask the chat instead.</CommandEmpty>
            <CommandGroup heading="Commands">
              <CommandItem onSelect={() => api('/run/brief', 'POST').then(() => go('jobs'))}><Play />Run the daily brief now</CommandItem>
              <CommandItem onSelect={() => go('jobs/new')}><Plus />New task</CommandItem>
              <CommandItem onSelect={() => go('chat/new')}><MessageSquare />New chat</CommandItem>
              <CommandItem onSelect={() => go('settings/accounts')}><KeyRound />Connect an app</CommandItem>
              <CommandItem onSelect={() => go('settings/goals')}><FileText />Edit goals and memory</CommandItem>
              <CommandItem onSelect={() => go('settings/schedules')}><Timer />Change schedules</CommandItem>
            </CommandGroup>
            <CommandGroup heading="Pages">
              {[...PAGES, ...SYSTEM, { id: 'settings', label: 'Settings', icon: Cog }].map(p => <CommandItem key={p.id} onSelect={() => go(p.id)}><p.icon />Go to {p.label}</CommandItem>)}
            </CommandGroup>
            {(threads.data?.length ?? 0) > 0 && <CommandGroup heading="Chats">{threads.data!.slice(0, 30).map(t => <CommandItem key={t.id} value={`chat ${t.title} ${t.id}`} onSelect={() => go(`chat/${t.id}`)}><Bot />{t.title}</CommandItem>)}</CommandGroup>}
            {(jobs.data?.length ?? 0) > 0 && <CommandGroup heading="Jobs and results">{jobs.data!.filter(j => !j.thread_id).slice(0, 60).map(j => (
              <CommandItem key={j.id} value={`${j.title} ${j.id}`} onSelect={() => go(j.state === 'succeeded' && j.score === null ? `inbox/${j.id}` : `jobs/${j.id}`)}>
                {j.state === 'succeeded' ? <Lightbulb /> : <Play />}<span className="flex-1 truncate">{j.title}</span><span className="text-xs text-muted-foreground">{j.state} {ago(j.finished_at ?? j.created_at)}</span>
              </CommandItem>))}</CommandGroup>}
          </CommandList>
        )}
      </div>
      <div className="flex gap-4 border-t px-4 py-2 text-xs text-muted-foreground"><span><Kbd k="Enter" /> {ask ? 'send' : 'run'}</span><span><Kbd k="Tab" /> {ask ? 'back to search' : 'ask the chat'}</span><span><Kbd k="Esc" /> close</span></div>
    </CommandDialog>
  )
}
