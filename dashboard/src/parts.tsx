import { useEffect, useState } from 'react'
import { AlertTriangle, Brain, Check, CircleDot, Clapperboard, Clock, Download, Globe, Image as ImageIcon, Info, KeyRound, Play, RotateCcw, Send, X } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { toast } from 'sonner'
import { cn } from '@/lib/utils'
import { api, ago, clock, DEPARTMENT, fmt, type Action, type Deliverable, type Job, type Proposal } from './api'
import { PROPOSAL_COPY } from './logic'
import { useItemKeys } from './keys'
import { Act, friendlyError, Kbd, SafeResponse, useOnline } from './ui'
import { hintFor } from './shortcuts'

const PLATFORM: Record<string, string> = { linkedin: 'LinkedIn', x: 'X', reddit: 'Reddit' }
// Needs you moves to the next item after an action, so the confirmation has to outlive the card.
const DONE: Record<string, string> = { research: 'Sent to the web researcher', memory: 'Saved to memory', creative: 'Image requested', read: 'Reading the account', studio: 'Studio job queued', create_issue: 'Issue created, run queued' }
const KIND_ICON = { research: Globe, memory: Brain, creative: ImageIcon, read: KeyRound, post: Send, studio: Clapperboard, create_issue: CircleDot }

function payloadText(p: Proposal) {
  const v = p.payload
  if (p.kind === 'research') return String(v.query ?? '')
  if (p.kind === 'creative' || p.kind === 'studio') return String(v.brief ?? '')
  if (p.kind === 'create_issue') return `${String(v.title ?? '')}\n\n${String(v.description ?? '')}`
  if (p.kind === 'memory' || p.kind === 'post') return String(v.text ?? '')
  return JSON.stringify(v.args ?? {}, null, 2)
}

/** `needs` is a caution (something leaves your PC), `bad` an error, `muted` plain information. */
export function Notice({ tone = 'needs', children }: { tone?: 'needs' | 'bad' | 'muted'; children: React.ReactNode }) {
  const I = tone === 'muted' ? Info : AlertTriangle
  return (
    <div role={tone === 'bad' ? 'alert' : undefined} className={cn('flex items-start gap-2.5 rounded-xl border px-3.5 py-3 text-sm',
      tone === 'needs' && 'border-needs/30 bg-needs/10 text-needs', tone === 'bad' && 'border-bad/30 bg-bad/10 text-bad', tone === 'muted' && 'bg-card text-muted-foreground')}>
      <I className="mt-0.5 size-4 shrink-0" aria-hidden="true" /><span className="min-w-0">{children}</span>
    </div>
  )
}

// Only a proposal that sends something off your PC is a caution; the rest is information.
const CAUTION = new Set(['research', 'read'])

/** A proposal with its kind-specific actions (spec v3 §3). `compact` is the in-chat card; `active` binds A/E/R. */
export function ProposalView({ p, compact = false, active = false, onDone }: { p: Proposal; compact?: boolean; active?: boolean; onDone?: () => void }) {
  const online = useOnline()
  const copy = PROPOSAL_COPY[p.kind]
  const Icon = KIND_ICON[p.kind] ?? Globe
  const [mode, setMode] = useState<'view' | 'edit' | 'reject' | 'schedule'>('view')
  const [draft, setDraft] = useState(payloadText(p))
  const [reason, setReason] = useState('')
  const [err, setErr] = useState<string | null>(null)
  const [state, setState] = useState(p.state)
  const pending = state === 'pending'
  const editable = p.kind === 'research' || p.kind === 'creative' || p.kind === 'memory' || p.kind === 'studio'
  const field = p.kind === 'research' ? 'query' : p.kind === 'creative' || p.kind === 'studio' ? 'brief' : 'text'
  const accept = (payload?: Record<string, unknown>) =>
    api(`/proposals/${p.id}/accept`, 'POST', payload ? { payload } : undefined).then(() => { // keep the schedule form's confirmation on screen
      setState('accepted'); setMode(m => (m === 'schedule' ? m : 'view')); if (DONE[p.kind]) toast.success(DONE[p.kind]); onDone?.() }, e => setErr(String(e.message)))
  const reject = () => api(`/proposals/${p.id}/dismiss`, 'POST', { reason: reason || null }).then(() => { setState('dismissed'); toast(reason ? 'Rejected. The chat will learn from your reason.' : 'Rejected.'); onDone?.() }, e => setErr(String(e.message)))
  useItemKeys(active && pending && online && mode === 'view' ? `p${p.id}` : null, {
    'item.accept': () => { if (p.kind === 'post') setMode('schedule'); else void accept() },
    'item.edit': () => editable && setMode('edit'),
    'item.reject': () => setMode('reject'),
  })
  const scheduleInit = { platform: String(p.payload.platform ?? 'linkedin'), text: String(p.payload.text ?? ''), title: (p.payload.title as string) ?? '', subreddit: (p.payload.subreddit as string) ?? '', creative: (p.payload.creative_job_id as number) ?? null }
  return (
    <div className={cn(compact && 'overflow-hidden rounded-2xl border bg-card')}>
      {compact && (
        <div className="flex items-center gap-3 border-b px-4 py-3">
          <span className="grid size-8 place-items-center rounded-lg bg-muted"><Icon className="size-4" /></span>
          <div className="flex-1"><div className="font-medium">{copy.q(p)}</div><div className="text-sm text-muted-foreground">{copy.consequence}</div></div>
          {!pending && <Badge variant="secondary">{state === 'accepted' ? 'Accepted' : state === 'dismissed' ? 'Not this one' : state}</Badge>}
        </div>
      )}
      <div className={cn(compact ? 'px-4 py-3' : 'flex flex-col gap-5')}>
        {mode === 'edit'
          ? <Textarea rows={compact ? 4 : 6} value={draft} onChange={e => setDraft(e.target.value)} aria-label="Edit before accepting" autoFocus className={cn(!compact && 'text-lg leading-8')} />
          : p.kind === 'read' ? <pre className="whitespace-pre-wrap rounded-xl border bg-card p-4 font-mono text-xs">{payloadText(p)}</pre>
            : <blockquote className={cn('whitespace-pre-wrap text-pretty', compact ? 'text-[15px] leading-7' : 'rounded-2xl border bg-card px-6 py-5 text-lg leading-8')}>{payloadText(p)}</blockquote>}
        {p.kind === 'creative' && p.result_job_id && <img className="mt-3 w-full max-w-sm rounded-lg border" width={384} height={384} src={`/creatives/${p.result_job_id}.png`} alt="The image made from this brief" />}
        {!compact && <Notice tone={CAUTION.has(p.kind) ? 'needs' : 'muted'}>{copy.consequence}</Notice>}
        {!compact && <p className="text-sm text-muted-foreground">{copy.why}.{p.thread_title && <> Proposed in the chat <a className="text-foreground underline underline-offset-4" href={`#/chat/${p.thread_id}`}>{p.thread_title}</a>.</>}</p>}
        {mode === 'schedule' && <div className="mt-3"><Schedule init={scheduleInit} jobId={null} onDone={() => { void accept() }} /></div>}
      </div>
      {pending && mode !== 'schedule' && (
        <div className={cn('flex flex-wrap items-center gap-2', compact ? 'border-t px-4 py-3' : 'sticky bottom-0 -mx-8 mt-6 border-t bg-background/90 px-8 py-3 backdrop-blur')}>
          {mode === 'view' && <>
            <Act variant="default" k={active ? hintFor('item.accept') : undefined} onRun={async () => (p.kind === 'post' ? setMode('schedule') : accept())}>{p.kind === 'post' ? 'Open schedule form' : p.kind === 'research' ? 'Send' : p.kind === 'memory' ? 'Save' : p.kind === 'read' ? 'Read' : p.kind === 'studio' ? 'Make it' : p.kind === 'create_issue' ? 'Create it' : 'Make image'}</Act>
            {editable && <Button variant="outline" size="sm" disabled={!online} onClick={() => setMode('edit')}>Edit{active && <Kbd k={hintFor('item.edit')} />}</Button>}
            <span className="flex-1" />
            <Button variant="ghost" size="sm" disabled={!online} onClick={() => setMode('reject')}>Not this one{active && <Kbd k={hintFor('item.reject')} />}</Button>
          </>}
          {mode === 'edit' && <><Act variant="default" onRun={() => accept({ ...p.payload, [field]: draft })}>Accept edited text</Act><Button variant="ghost" size="sm" onClick={() => { setDraft(payloadText(p)); setMode('view') }}>Cancel</Button><span className="text-xs text-muted-foreground">The daemon checks your edit before it runs.</span></>}
          {mode === 'reject' && <><Input className="h-8 min-w-48 flex-1" autoFocus placeholder="Why not? (optional, the chat learns from it)" value={reason} onChange={e => setReason(e.target.value)} aria-label="Reason for rejecting"
            onKeyDown={e => { if (e.key === 'Enter') void reject(); if (e.key === 'Escape') { e.stopPropagation(); if (!reason || confirm('Discard your reason?')) setMode('view') } }} /><Act onRun={reject}>Reject</Act><Button variant="ghost" size="sm" onClick={() => setMode('view')}>Cancel</Button></>}
        </div>
      )}
      {err && <p className="px-4 pb-3 text-sm text-bad" role="alert">{err}</p>}
    </div>
  )
}

const localInput = (ts: number) => { const d = new Date(ts * 1000); d.setMinutes(d.getMinutes() - d.getTimezoneOffset()); return d.toISOString().slice(0, 16) }

/** Split a draft into platform, Reddit title and body (drafts start with `LinkedIn:` / `X:` / `Reddit:`). */
export function parseDraft(d: string) {
  const lines = d.split('\n')
  const head = lines[0].trim().toLowerCase()
  const platform = head.startsWith('x:') ? 'x' : head.startsWith('reddit') ? 'reddit' : 'linkedin'
  let body = lines.slice(/^(linkedin|x|reddit)\s*:/i.test(lines[0].trim()) ? 1 : 0)
  let title = ''
  if (body[0]?.trim().toLowerCase().startsWith('title:')) { title = body[0].trim().slice(6).trim(); body = body.slice(1) }
  return { platform, title, body: body.join('\n').trim() }
}

const selectCls = 'h-9 rounded-md border bg-background px-2 text-sm text-foreground'
const TOOLKIT: Record<string, string> = { linkedin: 'linkedin', x: 'twitter', reddit: 'reddit' }

/** The only way a post gets approved: the author confirms the exact text and time here (validate_action checks it). */
export function Schedule({ init, jobId, onDone }: { init: { platform: string; text: string; title?: string; subreddit?: string; creative?: number | null; deliverable?: number | null; video?: boolean }; jobId: number | null; onDone?: () => void }) {
  const [platform, setPlatform] = useState(init.platform)
  const [text, setText] = useState(init.text)
  const [title, setTitle] = useState(init.title ?? '')
  const [subreddit, setSubreddit] = useState(init.subreddit ?? '')
  const [when, setWhen] = useState(localInput(Math.floor(Date.now() / 1000) + 3600))
  const [done, setDone] = useState<string | null>(null)
  const [conns, setConns] = useState<Record<string, { connected: boolean }> | null>(null)
  useEffect(() => { api<Record<string, { connected: boolean }>>('/connections').then(setConns, () => setConns(null)) }, [])
  const linked = (pl: string) => !conns || !!conns[TOOLKIT[pl]]?.connected // unknown counts as linked; the daemon checks again
  const over = platform === 'x' && text.length > 280
  const submit = () => api<{ id: number }>('/actions', 'POST', { platform, text, run_at: Math.floor(new Date(when).getTime() / 1000), title: title || null, subreddit: subreddit || null, job_id: jobId, creative_job_id: platform === 'linkedin' ? init.creative ?? null : null, deliverable_id: platform === 'linkedin' ? init.deliverable ?? null : null })
    .then(r => { setDone(`Scheduled as post #${r.id}. It's on the Inbox, Posts tab.`); onDone?.() })
  if (done) return <p role="status" className="flex items-center gap-2 text-sm text-ok"><Check className="size-4" />{done}</p>
  return (
    <form className="flex flex-col gap-3" onSubmit={e => e.preventDefault()} onKeyDown={e => { if (e.key === 'Enter' && (e.ctrlKey || e.metaKey) && !over) void submit() }}>
      <div className="flex flex-wrap gap-2">
        <select className={selectCls} value={platform} onChange={e => setPlatform(e.target.value)} aria-label="Platform">{Object.keys(PLATFORM).map(pl => <option key={pl} value={pl} disabled={!linked(pl)}>{PLATFORM[pl]}{linked(pl) ? '' : ' (not connected)'}</option>)}</select>
        <Input className="w-auto" type="datetime-local" value={when} onChange={e => setWhen(e.target.value)} aria-label="Publish time" />
        {platform === 'reddit' && <><Input className="w-44" placeholder="Subreddit, without r/" value={subreddit} onChange={e => setSubreddit(e.target.value)} aria-label="Subreddit" /><Input className="w-56" placeholder="Title" value={title} onChange={e => setTitle(e.target.value)} aria-label="Reddit title" /></>}
      </div>
      <Textarea rows={6} value={text} onChange={e => setText(e.target.value)} aria-label="Post text" />
      {init.creative && <p className="text-sm text-muted-foreground">{platform === 'linkedin' ? `The image from creative #${init.creative} is attached.` : 'Images attach to LinkedIn posts only.'}</p>}
      {init.deliverable && !init.video && <p className="text-sm text-muted-foreground">{platform === 'linkedin' ? 'The studio image is attached.' : 'Images attach to LinkedIn posts only.'}</p>}
      {init.deliverable && init.video && (
        <div className="flex flex-col gap-2 rounded-xl border p-3">
          <video className="w-full max-w-xs rounded-lg border bg-black" src={`/deliverables/${init.deliverable}`} controls preload="metadata" aria-label="The video you are about to post" />
          <p className="text-sm text-muted-foreground">This exact video goes to {PLATFORM[platform]}, with the text above.</p>
        </div>
      )}
      {!linked(platform) && <Notice tone="bad">{PLATFORM[platform]} isn't connected. <a className="underline" href="#/settings/accounts">Connect it in Accounts</a>, or pick another platform.</Notice>}
      <div className="flex flex-wrap items-center gap-3">
        <Act variant="default" onRun={submit} disabled={!linked(platform) || over}>Schedule post</Act>
        <span className={cn('text-xs', over ? 'text-bad' : 'text-muted-foreground')}>{text.length} characters{over ? ', too long for X (280)' : ''}. Goes out publicly on {PLATFORM[platform]} at the time you set.</span>
      </div>
    </form>
  )
}

const REASONS = ['Too shallow', 'Already knew', 'Wrong topic', 'Wrong tone']

/** A finished result: the document plus one question, "was this useful?" (U / N). */
export function ResultView({ job, active }: { job: Job; active: boolean }) {
  const online = useOnline()
  const [askReason, setAskReason] = useState(false)
  const [note, setNote] = useState('')
  const [msg, setMsg] = useState<string | null>(null)
  const score = (s: 1 | -1, reason?: string) => api<{ topic_paused: boolean }>(`/jobs/${job.id}/score`, 'POST', { score: s, reason: reason ?? null, note: note || null })
    .then(r => { const m = r.topic_paused ? 'Saved. This topic is now paused after three “not useful” answers; unpause it in Settings, Schedules.' : 'Saved.'; setMsg(m); toast.success(s > 0 ? 'Marked useful' : 'Marked not useful', { description: r.topic_paused ? m : undefined }) }, e => setMsg(String(e.message)))
  useItemKeys(active && online && job.score === null ? `r${job.id}` : null, { 'item.useful': () => void score(1), 'item.not_useful': () => setAskReason(true) })
  const drafts = job.kind === 'drafts' ? (job.output ?? '').split(/^\s*---\s*$/m).map(s => s.trim()).filter(Boolean) : null
  return (
    <div className="flex min-h-full flex-col">
      <div className="mx-auto w-full max-w-[720px] flex-1 px-8 py-8">
        <p className="text-sm text-muted-foreground">{DEPARTMENT[job.kind] ?? job.kind}, finished {fmt(job.finished_at)}</p>
        <h2 className="mt-1 mb-6 text-[28px] leading-9 font-semibold tracking-tight text-balance">{job.title}</h2>
        {drafts ? drafts.map((d, i) => <Draft key={i} text={d} jobId={job.id} />) : <SafeResponse text={job.output ?? ''} kind={job.kind} />}
      </div>
      <div className="sticky bottom-0 flex flex-wrap items-center gap-2 border-t bg-background/90 px-8 py-3 backdrop-blur">
        {job.score !== null ? <span className="text-sm text-muted-foreground">You marked this {job.score > 0 ? 'useful' : 'not useful'}{job.score_reason ? `: ${job.score_reason}` : ''}.</span> : askReason ? <>
          <span className="text-sm text-muted-foreground">What was wrong?</span>
          {REASONS.map(r => <Act key={r} onRun={() => score(-1, r)}>{r}</Act>)}
          <Input className="h-8 w-48" placeholder="Or write a note" value={note} onChange={e => setNote(e.target.value)} aria-label="Note" />
          <Act onRun={() => score(-1)}>Save</Act>
        </> : <>
          <span className="text-sm text-muted-foreground">Was this useful? Your answer shapes the next ones.</span><span className="flex-1" />
          <Act onRun={() => score(1)} k={active ? hintFor('item.useful') : undefined}><Check className="size-3.5" />Useful</Act>
          <Button variant="outline" size="sm" disabled={!online} onClick={() => setAskReason(true)}><X className="size-3.5" />Not useful{active && <Kbd k={hintFor('item.not_useful')} />}</Button>
        </>}
        <span className="flex-1" />
        <Act variant="ghost" onRun={() => api('/opportunities', 'POST', { title: job.title, job_id: job.id }).then(() => setMsg('Tracked on Opportunities.'))}>Track as opportunity</Act>
        {msg && <span className="text-sm text-muted-foreground" role="status">{msg}</span>}
      </div>
    </div>
  )
}

function Draft({ text, jobId }: { text: string; jobId: number }) {
  const [open, setOpen] = useState(false)
  const d = parseDraft(text)
  return (
    <div className="mb-4 rounded-2xl border bg-card p-4">
      <p className="mb-2 text-sm text-muted-foreground">{PLATFORM[d.platform]} draft{d.title ? `: ${d.title}` : ''}</p>
      <SafeResponse text={d.body} kind="drafts" />
      <div className="mt-3 flex gap-2">
        <Button variant="outline" size="sm" onClick={() => setOpen(o => !o)}>{open ? 'Close' : 'Schedule this'}</Button>
        <Act variant="ghost" onRun={() => navigator.clipboard.writeText(d.body)}>Copy text</Act>
      </div>
      {open && <div className="mt-4"><Schedule init={{ platform: d.platform, text: d.body, title: d.title }} jobId={jobId} /></div>}
    </div>
  )
}

const TOOL_LABEL: Record<string, string> = { WebSearch: 'Searched the web', WebFetch: 'Read a web page', Read: 'Read a file', Grep: 'Searched the code', Glob: 'Listed files', Bash: 'Ran a command', Skill: 'Used a skill' }

/** Studio files: images and video inline, other files as downloads. Images can go on a LinkedIn post. */
export function Deliverables({ items, jobId }: { items: Deliverable[]; jobId: number }) {
  const [post, setPost] = useState<number | null>(null)
  if (!items.length) return null
  return (
    <div className="flex flex-col gap-3">
      {items.map(d => (
        <div key={d.id} className="flex flex-col gap-2">
          {d.mime.startsWith('image/') && <img className="w-full max-w-md rounded-lg border" src={`/deliverables/${d.id}`} alt={d.name} />}
          {d.mime.startsWith('video/') && <video className="w-full max-w-md rounded-lg border" src={`/deliverables/${d.id}`} controls preload="metadata" aria-label={d.name} />}
          <div className="flex flex-wrap items-center gap-2 text-sm">
            <a className="inline-flex items-center gap-1.5 underline underline-offset-4" href={`/deliverables/${d.id}`} download={d.name}><Download className="size-3.5" />{d.name}</a>
            <span className="text-xs text-muted-foreground">{(d.size / 1048576).toFixed(1)} MB</span>
            {d.mime.startsWith('image/') && <Button size="sm" variant="outline" onClick={() => setPost(p => (p === d.id ? null : d.id))}>Attach to post</Button>}
            {d.mime === 'video/mp4' && <Button size="sm" variant="outline" onClick={() => setPost(p => (p === d.id ? null : d.id))}>Post to LinkedIn</Button>}
            {d.mime.startsWith('video/') && d.mime !== 'video/mp4' && <span className="text-xs text-muted-foreground">Only H.264 MP4 can be posted.</span>}
          </div>
          {post === d.id && <div className="rounded-xl border p-3"><Schedule init={{ platform: 'linkedin', text: '', deliverable: d.id, video: d.mime === 'video/mp4' }} jobId={jobId} /></div>}
        </div>
      ))}
    </div>
  )
}

/** Job detail: why it stopped, its steps (collapsed by tool), its output and its controls. */
export function JobTrace({ job, onChange }: { job: Job; onChange?: () => void }) {
  const [showPrompt, setShowPrompt] = useState(false)
  const [stopping, setStopping] = useState(false)
  const grouped: { tool: string; items: string[] }[] = []
  for (const s of job.steps ?? []) { const last = grouped[grouped.length - 1]; if (last && last.tool === s.tool) last.items.push(s.detail); else grouped.push({ tool: s.tool, items: [s.detail] }) }
  const canRetry = (job.state === 'failed' || job.state === 'cancelled') && !['chat', 'read'].includes(job.kind)
  return (
    <div className="flex h-full flex-col">
      <div className="flex-1 overflow-auto px-5 py-5">
        <p className="text-sm text-muted-foreground">{DEPARTMENT[job.kind] ?? job.kind}{job.kind === 'eng_review' ? ', read-only inside the repo' : ''}</p>
        <h2 className="mt-1 mb-4 text-xl font-semibold tracking-tight">{job.title}</h2>
        <div className="flex flex-col gap-4">
          {job.state === 'failed' && <Notice tone="bad">{friendlyError(job.error) || 'It failed without a reason.'} {job.attempts > 1 ? `Stopped after ${job.attempts} attempts.` : ''}{friendlyError(job.error) !== job.error && <span className="mt-1 block text-xs opacity-75">Error code: {job.error}</span>}</Notice>}
          {job.state === 'cancelled' && <p className="text-sm text-muted-foreground">{friendlyError(job.error) || 'Cancelled.'}</p>}
          {job.state === 'running' && <p className="flex items-center gap-2 text-sm text-run"><Play className="size-4" />Running since {clock(job.started_at ?? job.created_at)}.</p>}
          {job.state === 'queued' && (job.not_before && job.not_before > Date.now() / 1000
            ? <p className="flex items-center gap-2 text-sm text-muted-foreground"><Clock className="size-4" />Scheduled for {new Date(job.not_before * 1000).toLocaleString()}. It starts then, not after the current job.</p>
            : <p className="flex items-center gap-2 text-sm text-muted-foreground"><Clock className="size-4" />Queued {ago(job.created_at)} ago. It runs after the current job.</p>)}
          <dl className="grid grid-cols-[110px_1fr] gap-1.5 text-sm">
            <dt className="text-muted-foreground">Started</dt><dd>{fmt(job.started_at) || 'Not yet'}</dd>
            <dt className="text-muted-foreground">Finished</dt><dd>{fmt(job.finished_at) || '—'}</dd>
            <dt className="text-muted-foreground">Attempts</dt><dd>{job.attempts}</dd>
            {job.num_turns != null && <><dt className="text-muted-foreground">Turns</dt><dd>{job.num_turns}</dd></>}
            {job.cost_usd != null && <><dt className="text-muted-foreground">API price</dt><dd>${job.cost_usd.toFixed(3)} if billed by API; your subscription covers it</dd></>}
          </dl>
          {grouped.length > 0 && <div className="divide-y rounded-xl border">{grouped.map((g, i) => (
            <Collapsible key={i}>
              <CollapsibleTrigger className="flex w-full items-center justify-between px-3 py-2 text-left text-sm font-medium">{TOOL_LABEL[g.tool] ?? g.tool}{g.items.length > 1 ? `, ${g.items.length} times` : ''}</CollapsibleTrigger>
              <CollapsibleContent><ul className="list-disc px-8 pb-2 text-xs text-muted-foreground">{g.items.map((d, j) => <li key={j} className="break-all">{d || '(no detail)'}</li>)}</ul></CollapsibleContent>
            </Collapsible>))}</div>}
          {job.output && job.kind !== 'creative' && <SafeResponse text={job.output} kind={job.kind} />}
          {job.deliverables && <Deliverables items={job.deliverables} jobId={job.id} />}
          {job.kind === 'creative' && job.state === 'succeeded' && <img className="w-full max-w-sm rounded-lg border" src={`/creatives/${job.id}.png`} alt={job.title} />}
          {showPrompt && <pre className="whitespace-pre-wrap rounded-lg bg-muted p-3 font-mono text-xs">{job.sent_prompt ?? job.prompt}</pre>}
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 border-t px-5 py-3">
        <Button variant="outline" size="sm" onClick={() => setShowPrompt(s => !s)}>{showPrompt ? 'Hide prompt' : 'Show prompt'}</Button>
        <span className="flex-1" />
        {(job.state === 'queued' || job.state === 'running') && (stopping
          ? <Button variant="destructive" size="sm" disabled aria-live="polite">Cancelling…</Button>
          : <Act variant="destructive" onRun={() => { setStopping(true); return api(`/jobs/${job.id}/cancel`, 'POST').then(onChange, e => { setStopping(false); throw e }) }}>Cancel</Act>)}
        {job.state === 'failed' && !job.dismissed_at && <Act variant="ghost" onRun={() => api(`/jobs/${job.id}/dismiss`, 'POST').then(onChange)}>Dismiss</Act>}
        {canRetry && <Act variant="default" onRun={() => api(`/jobs/${job.id}/retry`, 'POST').then(onChange)}><RotateCcw className="size-3.5" />Run again</Act>}
      </div>
    </div>
  )
}

/** An unknown or missed post: never "approve" (it may already be live). */
export function PostProblem({ a, onChange }: { a: Action; onChange?: () => void }) {
  return (
    <div className="flex flex-col gap-4 p-6">
      <div><p className="text-sm text-muted-foreground">Post to {PLATFORM[a.platform]}, planned for {fmt(a.run_at)}</p><h2 className="mt-1 text-2xl font-semibold tracking-tight">{a.state === 'missed' ? 'This post missed its time' : 'Did this post go out?'}</h2></div>
      <Notice tone="bad">{a.error}</Notice>
      {a.deliverable_id && a.deliverable_mime === 'video/mp4' && <video className="w-full max-w-sm rounded-lg border bg-black" src={`/deliverables/${a.deliverable_id}`} controls preload="metadata" aria-label={a.deliverable_name ?? 'the video'} />}
      <div className="rounded-xl border bg-card px-4 py-3 text-[15px] leading-7 whitespace-pre-wrap">{a.text}</div>
      <p className="text-sm text-muted-foreground">{a.state === 'missed' ? 'The PC was off or asleep past the late window. Schedule it again if it still matters.' : `Check your ${PLATFORM[a.platform]} profile before doing anything, so it isn't posted twice.`}</p>
      <div className="flex gap-2"><Act variant="default" onRun={() => api(`/actions/${a.id}/resolve`, 'POST').then(onChange)}>Mark resolved</Act><Button variant="outline" size="sm" asChild><a href="#/inbox/posts">See all posts</a></Button></div>
      <Collapsible><CollapsibleTrigger className="text-sm text-muted-foreground underline">Schedule it again</CollapsibleTrigger>
        <CollapsibleContent className="mt-3"><Schedule init={{ platform: a.platform, text: a.text, title: a.title ?? '', subreddit: a.subreddit ?? '', creative: a.creative_job_id, deliverable: a.deliverable_id ?? null, video: a.deliverable_mime === 'video/mp4' }} jobId={a.job_id} onDone={onChange} /></CollapsibleContent></Collapsible>
    </div>
  )
}
