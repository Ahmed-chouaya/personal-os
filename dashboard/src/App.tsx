import { useCallback, useEffect, useRef, useState } from 'react'
import { Bot, FileText, KeyRound, Lightbulb, MessageSquare, Play, Plus, Settings as Cog, Timer, TriangleAlert } from 'lucide-react'
import { CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from '@/components/ui/command'
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { api, ago, type Action, type Autopilot, type Job, type Proposal, type Status } from './api'
import { rankNeeds, shortcutAllowed, type Need } from './logic'
import { itemKeys } from './keys'
import { Assistant, Column, GroupLabel, Header, ListItem, PAGES, Rail, SYSTEM } from './shell'
import { Kbd, Online, useFetch } from './ui'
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
      ws = new WebSocket(`ws://${location.host}/api/ws`)
      ws.onopen = () => { setOnline(true); setLostAt(null); setTick(t => t + 1) }
      ws.onmessage = ev => {
        // v5 §3: a run's steps stream in as {"type":"run","job_id","steps"}; merge by step id.
        try {
          const m = JSON.parse(String(ev.data))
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
  const [singleKeys] = useState(() => { try { return localStorage.getItem('pos.singleKeys') !== 'off' } catch { return true } })
  const g = useRef(0)

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); setPalette(p => (p ? false : 'search')); return }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'j') {
        e.preventDefault()
        // The assistant's ask box when it's on screen, otherwise the palette in Ask mode.
        const box = document.querySelector<HTMLElement>('[aria-label="Ask your chief of staff"]')
        if (box && box.offsetParent) box.focus(); else setPalette('ask')
        return
      }
      if (e.key === 'Escape' && !document.querySelector('[role=dialog]')) { dispatchEvent(new Event('pos:escape')); return }
      if (!shortcutAllowed(e, singleKeys)) return
      const k = e.key.toLowerCase()
      if (g.current && Date.now() - g.current < 1000) {
        g.current = 0
        const target = PAGES.find(p => p.key === k)?.id ?? (k === 'i' || k === 'h' ? 'work' : k === 's' ? 'settings' : k === 'v' ? 'overview' : k === 'j' ? 'jobs' : k === 'o' ? 'opportunities' : null)
        if (target) { e.preventDefault(); nav(target) }
        return // after G, a second key is never a single-key shortcut
      }
      g.current = 0
      if (k === 'g') { g.current = Date.now(); return }
      if (k === 'j' || e.key === 'ArrowDown') { e.preventDefault(); dispatchEvent(new CustomEvent('pos:move', { detail: 1 })); return }
      if (k === 'k' || e.key === 'ArrowUp') { e.preventDefault(); dispatchEvent(new CustomEvent('pos:move', { detail: -1 })); return }
      if (k === '?') { setSheet(true); return }
      const h = itemKeys.current?.map[k as 'a']
      if (h) { e.preventDefault(); h() }
    }
    addEventListener('keydown', onKey)
    return () => removeEventListener('keydown', onKey)
  }, [nav, singleKeys])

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
          <DialogHeader><DialogTitle>Keyboard shortcuts</DialogTitle><DialogDescription>Single-key shortcuts can be turned off in Settings, General.</DialogDescription></DialogHeader>
          <dl className="grid grid-cols-[170px_1fr] gap-2 text-sm">{SHORTCUTS.flatMap(([k, v]) => [<dt key={k + 'k'} className="text-sm text-muted-foreground">{k}</dt>, <dd key={k + 'v'}>{v}</dd>])}</dl>
        </DialogContent>
      </Dialog>
      <div className="sr-only" aria-live="polite">{needs.length ? `${needs.length} things need you` : 'Nothing needs you'}</div>
    </Online.Provider>
  )
}

const SHORTCUTS: [string, string][] = [['Ctrl K', 'Search and commands; Tab switches to asking the chat'], ['Ctrl J', 'Ask your chief of staff (anywhere)'], ['G then W T P C I S', 'Go to Work, Team, Projects, Chat, Inbox (Work) or Settings'], ['B', 'On Work: switch between the list and the board'], ['J K or ↑ ↓', 'Move through a list'], ['Esc', 'Close or go back'], ['A', 'Accept the selected item, or open its schedule form'], ['E', 'Edit before accepting'], ['R', 'Reject, with an optional reason'], ['U  N', 'Mark a result useful or not useful'], ['?', 'This sheet']]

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
          <p className="text-muted-foreground">Keyboard: G then W, T, P or C for the main pages; Ctrl K for search and commands; Ctrl J to ask.</p>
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
              {[...PAGES, ...SYSTEM.map(s => ({ ...s, key: '' })), { id: 'settings', label: 'Settings', icon: Cog }].map(p => <CommandItem key={p.id} onSelect={() => go(p.id)}><p.icon />Go to {p.label}</CommandItem>)}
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
