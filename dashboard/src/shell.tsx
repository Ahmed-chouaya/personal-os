import { useEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowUp, Calendar, ChartColumn, CircleHelp, GitBranch, Inbox, LayoutGrid, Lightbulb, ListTodo, Mail, MessageSquare, NotebookText, Play, Plus, Send, Settings, Timer, Users } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'
import { api, clock, type LogEvent, type Status } from './api'
import { Dot, Kbd, useFetch } from './ui'
import { hintFor } from './shortcuts'

export const PAGES = [
  { id: 'work', label: 'Work', icon: ListTodo },
  { id: 'team', label: 'Team', icon: Users },
  { id: 'projects', label: 'Projects', icon: GitBranch },
  { id: 'chat', label: 'Chat', icon: MessageSquare },
] as const

/** The old pages, kept under Help › System (v5 §3). */
export const SYSTEM = [
  { id: 'overview', label: 'Overview', icon: LayoutGrid },
  { id: 'home', label: 'Needs you', icon: Inbox },
  { id: 'inbox', label: 'Research inbox', icon: NotebookText },
  { id: 'jobs', label: 'Jobs', icon: Play },
  { id: 'timeline', label: 'Timeline', icon: Timer },
  { id: 'opportunities', label: 'Opportunities', icon: Lightbulb },
  { id: 'docs', label: 'Docs', icon: NotebookText },
  { id: 'analytics', label: 'Analytics', icon: ChartColumn },
] as const

export function Rail({ page, needs }: { page: string; needs: number }) {
  const item = (id: string, label: string, Icon: typeof Inbox, dot = false) => (
    <Tooltip key={id}>
      <TooltipTrigger asChild>
        <a href={`#/${id}`} aria-label={label} aria-current={page === id ? 'page' : undefined}
          className={cn('relative grid size-10 place-items-center rounded-xl text-faint transition-colors hover:bg-accent hover:text-foreground', page === id && 'bg-accent text-foreground')}>
          <Icon className="size-[18px]" />
          {dot && <span className="absolute top-1.5 right-1.5 size-2 rounded-full border-2 border-background bg-needs" />}
        </a>
      </TooltipTrigger>
      <TooltipContent side="right">{label}</TooltipContent>
    </Tooltip>
  )
  return (
    <nav aria-label="Main" className="flex w-[60px] shrink-0 flex-col items-center gap-1.5 border-r py-3.5">
      <div className="mb-3 grid size-8 place-items-center rounded-lg bg-primary text-sm font-bold text-primary-foreground">P</div>
      {PAGES.map(p => item(p.id, p.id === 'work' && needs ? `${p.label} (${needs})` : p.label, p.icon, p.id === 'work' && needs > 0))}
      <div className="mt-2 flex flex-col items-center gap-1.5">{item('help', 'Help and system', CircleHelp)}{item('settings', 'Settings', Settings)}</div>
      <div className="mt-auto grid size-8 place-items-center rounded-full bg-muted text-xs font-semibold">A</div>
    </nav>
  )
}

/** The list column: title, optional actions, then content. */
export function Column({ title, actions, children, width = 'w-[300px]' }: { title: string; actions?: ReactNode; children: ReactNode; width?: string }) {
  return (
    <aside className={cn('flex shrink-0 flex-col border-r bg-card', width)}>
      <div className="flex h-14 shrink-0 items-center gap-2 px-4"><h1 className="text-lg font-semibold tracking-tight">{title}</h1><span className="flex-1" />{actions}</div>
      <div className="flex-1 overflow-auto pb-3">{children}</div>
    </aside>
  )
}

export function ListItem({ selected, tone, title, sub, meta, onClick, href }: { selected?: boolean; tone?: 'needs' | 'ok' | 'bad' | 'run' | 'faint'; title: string; sub?: string; meta?: string; onClick?: () => void; href?: string }) {
  const cls = cn('mx-2 flex w-[calc(100%-1rem)] items-start gap-2.5 rounded-xl px-2.5 py-2.5 text-left transition-colors hover:bg-accent', selected && 'bg-accent')
  const body = <>
    {tone && <span className="mt-1.5"><Dot tone={tone} /></span>}
    <span className="min-w-0 flex-1"><span className="block truncate font-medium">{title}</span>{sub && <span className="block truncate text-[13px] text-muted-foreground">{sub}</span>}</span>
    {meta && <time className="text-xs whitespace-nowrap text-faint tabular-nums">{meta}</time>}
  </>
  return href ? <a href={href} className={cls} aria-current={selected ? 'true' : undefined}>{body}</a> : <button type="button" className={cls} aria-current={selected ? 'true' : undefined} onClick={onClick}>{body}</button>
}

export function GroupLabel({ children, count }: { children: ReactNode; count?: number }) {
  return <div className="flex items-center justify-between px-4 pt-3 pb-1.5 text-[12.5px] font-medium text-faint"><span>{children}</span>{count !== undefined && <Badge variant="secondary" className="tabular-nums">{count}</Badge>}</div>
}

/** Page header inside the main area. */
export function Header({ crumb, title, children }: { crumb?: string; title: string; children?: ReactNode }) {
  return (
    <header className="flex h-14 shrink-0 items-center gap-2.5 border-b px-5">
      {crumb && <><span className="shrink-0 text-faint">{crumb}</span><span className="text-faint">/</span></>}
      <h1 className="min-w-0 flex-1 truncate text-lg font-semibold tracking-tight" title={title}>{title}</h1>{children}
    </header>
  )
}

const APP_ICON: Record<string, typeof Mail> = { gmail: Mail, googlecalendar: Calendar, github: GitBranch, linkedin: Send, notion: NotebookText }
export const APP_NAME: Record<string, string> = { gmail: 'Gmail', googlecalendar: 'Google Calendar', github: 'GitHub', linkedin: 'LinkedIn', notion: 'Notion', reddit: 'Reddit', twitter: 'X (Twitter)', slack: 'Slack', googledrive: 'Google Drive' }
export const appName = (t: string) => APP_NAME[t] ?? t.charAt(0).toUpperCase() + t.slice(1)
const ACCEPTED: Record<string, string> = { research: 'Sent a question to research', memory: 'Saved to memory', post: 'Opened a post to schedule', read: 'Read an account', creative: 'Asked for an image' }
/** Event messages in plain words: drops internal prefixes like "user task:" and names accepted chat steps. */
export function eventText(e: { kind: string; message: string }) {
  const m = e.message.replace(/^user task:\s*/, '').replace(/^tracking:\s*/, '').replace(/^cancelled by user$/, 'Cancelled')
  if (e.kind === 'scored') { const s = /^(useful|not useful)\s+(.*)$/.exec(m); if (s) return `${s[2]}, marked ${s[1]}` }
  const acc = e.kind === 'proposal_accepted' && /^(\w+) \(chat #(\d+)\)$/.exec(m)
  return acc ? `${ACCEPTED[acc[1]] ?? acc[1]}, chat #${acc[2]}` : m
}

/** The chief of staff panel: what needs you, usage, today, connected apps, and a quick ask box (Ctrl+J). */
export function Assistant({ tick, status, needs, nav }: { tick: number; status: Status | null; needs: { decide: number; problems: number; read: number; total: number; ready: boolean }; nav: (p: string) => void }) {
  const events = useFetch<LogEvent[]>('/events', tick)
  const [conns, setConns] = useState<Record<string, { connected: boolean }> | null>(null)
  const [text, setText] = useState('')
  const box = useRef<HTMLTextAreaElement>(null)
  useEffect(() => { api<Record<string, { connected: boolean }>>('/connections').then(setConns, () => setConns({})) }, [])
  useEffect(() => { const f = () => box.current?.focus(); addEventListener('pos:ask', f); return () => removeEventListener('pos:ask', f) }, [])
  const left = status?.usage && status.now < status.usage.resets_at ? Math.round((1 - status.usage.utilization) * 100) : null
  const midnight = new Date(); midnight.setHours(0, 0, 0, 0)
  const today = (events.data ?? []).filter(e => e.ts * 1000 >= midnight.getTime() && ['succeeded', 'failed', 'action_done', 'action_approved', 'proposal_accepted'].includes(e.kind)).slice(0, 4)
  const jobs = useFetch<{ id: number; thread_id: number | null }[]>('/jobs?limit=200', tick)
  const threadOf = (id: number | null) => jobs.data?.find(j => j.id === id)?.thread_id ?? null
  const ask = () => { if (!text.trim()) return; try { sessionStorage.setItem('pos.ask', text.trim()) } catch { /* ignore */ } setText(''); nav('chat/new') }
  const connected = Object.entries(conns ?? {}).filter(([, v]) => v.connected)
  return (
    <aside aria-label="Chief of staff" className="hidden w-[340px] shrink-0 flex-col border-l bg-card xl:flex">
      <div className="flex h-14 shrink-0 items-center px-4"><h2 className="text-base font-semibold tracking-tight">Chief of staff</h2><span className="flex-1" /><Kbd k={hintFor('assistant')} /></div>
      <div className="grid flex-1 auto-rows-min grid-cols-2 gap-2.5 overflow-auto px-3.5">
        <a href="#/home" className={cn('rounded-2xl border p-3', needs.total ? 'border-needs bg-needs text-black' : 'bg-background hover:border-foreground/30')}>
          <p className="text-[13px] font-semibold">Needs you</p>
          <p className="text-3xl leading-9 font-semibold tracking-tighter tabular-nums">{needs.ready ? needs.total : '…'}</p>
          <p className={cn('text-xs', needs.total ? 'text-black/75' : 'text-muted-foreground')}>{!needs.ready ? 'Checking…' : needs.total ? [needs.decide && `${needs.decide} to decide`, needs.problems && `${needs.problems} went wrong`, needs.read && `${needs.read} to read`].filter(Boolean).join(', ') : 'All clear'}</p>
        </a>
        <a href="#/settings/general" title="Usage limits" className="rounded-2xl border bg-background p-3 hover:border-foreground/30">
          <p className="mb-2 text-[13px] font-semibold">This week</p>
          <div className="flex items-center gap-2.5">
            <div className="grid size-14 place-items-center rounded-full" style={{ background: `conic-gradient(var(--foreground) 0 ${left ?? 0}%, var(--border) 0)` }}>
              <div className="grid size-11 place-items-center rounded-full bg-background text-xs font-semibold">{left === null ? '—' : `${left}%`}</div>
            </div>
            <p className="text-xs text-muted-foreground">{left === null ? 'No reading yet' : 'usage left'}{status?.gate ? <><br /><span className="text-needs">paused</span></> : null}</p>
          </div>
        </a>
        <div className="col-span-2 rounded-2xl border bg-background p-3">
          <p className="mb-1 flex justify-between text-[13px] font-semibold">Today<span className="font-normal text-muted-foreground">{new Date().toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short' })}</span></p>
          {today.length === 0 && <p className="py-1 text-sm text-muted-foreground">Nothing has run yet today.</p>}
          {today.map(e => (
            <a key={e.id} href={threadOf(e.job_id) ? `#/chat/${threadOf(e.job_id)}` : e.job_id ? `#/jobs/${e.job_id}` : '#/timeline'} className="-mx-1 flex items-center gap-2.5 rounded-md border-t px-1 py-1.5 text-[13px] first-of-type:border-t-0 hover:bg-accent">
              <span className="w-[4.5rem] shrink-0 text-xs whitespace-nowrap text-muted-foreground tabular-nums">{clock(e.ts)}</span><span className="min-w-0 flex-1 truncate">{eventText(e)}</span>
              <Dot tone={e.kind === 'failed' ? 'bad' : e.kind.startsWith('action') || e.kind === 'proposal_accepted' ? 'needs' : 'ok'} />
            </a>
          ))}
          {status?.running && <a href={`#/jobs/${status.running.id}`} className="flex items-center gap-2.5 border-t py-1.5 text-[13px] hover:bg-accent"><span className="w-[4.5rem] shrink-0 text-xs text-run">now</span><span className="min-w-0 flex-1 truncate">{status.running.title}</span><Dot tone="run" /></a>}
        </div>
        <div className="col-span-2 rounded-2xl border bg-background p-3">
          <p className="mb-2 flex justify-between text-[13px] font-semibold">Connected<span className="font-normal text-muted-foreground">{conns ? `${connected.length} apps` : 'checking'}</span></p>
          <div className="flex flex-wrap gap-2">
            {connected.map(([name]) => { const I = APP_ICON[name] ?? NotebookText; return <Tooltip key={name}><TooltipTrigger asChild><a href="#/settings/accounts" aria-label={appName(name)} className="grid size-9 place-items-center rounded-lg border bg-accent hover:border-foreground/30"><I className="size-4" /></a></TooltipTrigger><TooltipContent>{appName(name)}</TooltipContent></Tooltip> })}
            <a href="#/settings/accounts" aria-label="Connect an app" className="grid size-9 place-items-center rounded-lg border text-muted-foreground hover:text-foreground"><Plus className="size-4" /></a>
          </div>
        </div>
      </div>
      <div className="m-3.5 flex items-end gap-2 rounded-2xl border bg-background px-3 py-2.5">
        <textarea ref={box} rows={1} value={text} onChange={e => setText(e.target.value)} placeholder="Ask your chief of staff…" aria-label="Ask your chief of staff"
          className="max-h-32 min-h-6 flex-1 resize-none bg-transparent text-sm outline-none placeholder:text-faint" onKeyDown={e => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); ask() } }} />
        <button aria-label="Send to chat" onClick={ask} disabled={!text.trim()} className="grid size-7 place-items-center rounded-full bg-primary text-primary-foreground disabled:opacity-40"><ArrowUp className="size-4" /></button>
      </div>
    </aside>
  )
}
