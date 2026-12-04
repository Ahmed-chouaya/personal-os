import { useEffect, useMemo, useRef, useState } from 'react'
import { useChat } from '@ai-sdk/react'
import { DefaultChatTransport, type UIMessage } from 'ai'
import { FileText, Plus } from 'lucide-react'
import { Conversation, ConversationContent, ConversationEmptyState, ConversationScrollButton } from '@/components/ai-elements/conversation'
import { Message, MessageContent } from '@/components/ai-elements/message'
import { Shimmer } from '@/components/ai-elements/shimmer'
import { Suggestion } from '@/components/ai-elements/suggestion'
import { Tool, ToolContent, ToolHeader } from '@/components/ai-elements/tool'
import { Button } from '@/components/ui/button'
import { api, apiToken, type Deliverable, type Job, type Proposal } from '../api'
import type { PageProps } from '../App'
import { Deliverables, ProposalView, Notice } from '../parts'
import { Column, Header, ListItem } from '../shell'
import { friendlyError, SafeResponse, useFetch, useOnline } from '../ui'
import { Composer, type Attached } from '../composer'
import { levelName, type Catalog } from '../model-picker'

interface Thread { id: number; title: string; messages: Job[]; proposals: Proposal[]; running: number | null; deliverables?: Deliverable[] }
const strip = (s: string) => { const i = s.indexOf('```proposals'); return (i >= 0 ? s.slice(0, i) : s).trimEnd() }
interface Ask { text: string; files?: Attached[]; model?: string; effort?: string }
// A hand-off from another page (or a new chat): plain text, or JSON with files, model and effort.
const takeAsk = (): Ask | null => {
  try {
    const t = sessionStorage.getItem('pos.ask'); sessionStorage.removeItem('pos.ask')
    if (!t) return null
    try { const j = JSON.parse(t); if (j && typeof j.text === 'string') return j } catch { /* plain text */ }
    return { text: t }
  } catch { return null }
}
interface Att { name: string; kind: string; size: number }
const parseAtts = (s: string | null): Att[] => { try { return s ? JSON.parse(s) : [] } catch { return [] } }

/** Files on a sent message: image thumbnails open full size, videos play inline, other files download. */
function Attachments({ job, items }: { job?: number; items: (Att & { preview?: string })[] }) {
  if (!items.length) return null
  return (
    <div className="flex flex-wrap justify-end gap-2">
      {items.map((a, i) => {
        const href = job ? `/attachments/${job}/${i}` : undefined
        if (a.kind === 'video' && href) return <video key={i} src={href} controls preload="metadata" className="h-28 w-auto max-w-56 rounded-xl border bg-black" aria-label={a.name} />
        return a.kind === 'image' && (href || a.preview)
          ? <a key={i} href={href} target="_blank" rel="noreferrer" className="block overflow-hidden rounded-xl border"><img src={a.preview ?? href} alt={a.name} width={160} height={120} className="h-28 w-auto max-w-56 object-cover" /></a>
          : <a key={i} href={href} download={a.name} className="flex max-w-56 items-center gap-2 rounded-xl border bg-card px-2.5 py-2 text-sm hover:bg-accent"><FileText className="size-4 shrink-0 text-muted-foreground" /><span className="truncate">{a.name}</span></a>
      })}
    </div>
  )
}
/** A studio job in the thread: its steps while it runs (refreshed every 3 s), then its files. */
function StudioRun({ job, files, onChange }: { job: Job; files: Deliverable[]; onChange: () => void }) {
  const live = job.state === 'running' || job.state === 'queued'
  const [n, setN] = useState(0)
  useEffect(() => { if (!live) return; const t = setInterval(() => setN(x => x + 1), 3000); return () => clearInterval(t) }, [live])
  const detail = useFetch<Job>(live ? `/jobs/${job.id}` : null, n)
  const steps = detail.data?.steps ?? []
  return (
    <div className="flex flex-col gap-3">
      {live && <p className="text-sm text-muted-foreground">{job.state === 'queued' ? 'Queued. It starts after the current job.' : `Working in its sandbox: ${steps.length} step${steps.length === 1 ? '' : 's'} so far. It can take a while (the Studio time limit is in Settings).`}</p>}
      {live && steps.length > 0 && <ul className="flex flex-col gap-1 text-xs text-muted-foreground">{steps.slice(-6).map((s, i) => <li key={i} className="truncate"><span className="font-medium text-foreground">{s.tool}</span> {s.detail}</li>)}</ul>}
      {job.state === 'succeeded' && <Deliverables items={files} jobId={job.id} />}
      {job.state === 'succeeded' && job.output && <SafeResponse text={job.output} kind="task" />}
      {(job.state === 'failed' || job.state === 'cancelled') && <div className="flex flex-col items-start gap-2"><Notice tone="bad">{job.state === 'cancelled' ? 'Stopped.' : friendlyError(job.error)}</Notice><Button size="sm" variant="outline" onClick={() => void api(`/jobs/${job.id}/retry`, 'POST').then(onChange)}>Try again</Button></div>}
    </div>
  )
}

const SUGGESTIONS = ['What should I focus on today?', 'Research developers who build in public and compare my profile with theirs', 'Draft a LinkedIn post about what I shipped this week', 'How do I connect my Gmail?']

export default function Chat({ tick, nav, param }: PageProps) {
  const threads = useFetch<{ id: number; title: string; last: number | null }[]>('/threads', tick)
  const tid = param && /^\d+$/.test(param) ? Number(param) : param === 'new' ? null : threads.data?.[0]?.id ?? null
  const [visible, setVisible] = useState('')
  const list = (threads.data ?? []).filter(t => t.title.toLowerCase().includes(visible.toLowerCase()))
  return (
    <>
      <Column title="Chat" actions={<Button variant="outline" size="icon" className="size-8" aria-label="New chat" onClick={() => nav('chat/new')}><Plus className="size-4" /></Button>}>
        <div className="px-3 pb-2"><input value={visible} onChange={e => setVisible(e.target.value)} placeholder="Search conversations" aria-label="Search conversations" className="h-9 w-full rounded-lg border bg-transparent px-3 text-sm outline-none placeholder:text-faint focus:border-ring" /></div>
        {list.map(t => <ListItem key={t.id} href={`#/chat/${t.id}`} selected={t.id === tid} title={t.title} sub={t.last ? new Date(t.last * 1000).toLocaleString(undefined, { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }) : 'No messages yet'} />)}
        {threads.data?.length === 0 && <p className="px-4 text-sm text-muted-foreground">No conversations yet.</p>}
      </Column>
      <ChatThread key={tid ?? 'new'} tid={tid} tick={tick} nav={nav} />
      <aside aria-label="What the chat can see" className="hidden w-[300px] shrink-0 flex-col gap-2.5 overflow-auto border-l bg-card p-3.5 xl:flex">
        <h2 className="flex h-10 items-center font-semibold">What it can see</h2>
        {[['Private context', 'Your goals, memory, the latest brief, and which accounts are connected. Never sent to web jobs.'],
          ['Can propose', 'Web research, reading an account you allowed, scheduling a post, saving to memory, making an image, or a studio job that renders video with your skills. Each one waits for your click.'],
          ['Cannot', 'Browse the web itself, send email, change files or settings, or post on its own.']].map(([t, d]) => (
          <div key={t} className="rounded-2xl border bg-background p-3"><p className="mb-1 text-[13px] font-semibold">{t}</p><p className="text-[13px] leading-5 text-muted-foreground">{d}</p></div>))}
      </aside>
    </>
  )
}

function ChatThread({ tid, tick, nav }: { tid: number | null; tick: number; nav: PageProps['nav'] }) {
  const online = useOnline()
  const thread = useFetch<Thread>(tid ? `/threads/${tid}` : null, tick)
  const [waiting, setWaiting] = useState<string | null>(null)
  const [err, setErr] = useState<string | null>(null)
  const settings = useFetch<Record<string, string>>('/settings', 0)
  // Model and effort start from Settings on a new chat, and from the last reply in an existing one.
  const [catalog, setCatalog] = useState<Catalog | null>(null)
  const [refreshing, setRefreshing] = useState(false)
  const loadModels = (refresh = false) => { setRefreshing(true); api<Catalog>(`/models${refresh ? '?refresh=1' : ''}`).then(setCatalog, () => setCatalog({ models: [], errors: { claude: 'the daemon could not list models' } })).finally(() => setRefreshing(false)) }
  useEffect(() => loadModels(), []) // eslint-disable-line react-hooks/exhaustive-deps
  const modelName = (id: string) => catalog?.models.find(m => m.id === id)?.name ?? id
  const [model, setModel] = useState<string | null>(null)
  const [effort, setEffort] = useState<string | null>(null)
  const [pendingFiles, setPendingFiles] = useState<Attached[]>([])
  const opts = useRef<{ model: string; effort: string; ids: string[] }>({ model: '', effort: '', ids: [] })
  const transport = useMemo(() => new DefaultChatTransport({
    api: '/api/chat',
    headers: { 'X-POS': apiToken() },
    // History lives in the daemon; send only the new message.
    prepareSendMessagesRequest: ({ messages }) => {
      const last = messages[messages.length - 1]
      const text = last?.parts.map(p => (p.type === 'text' ? p.text : '')).join('') ?? ''
      const o = opts.current
      return { body: { thread_id: tid, text, model: o.model || undefined, effort: o.effort || undefined, attachments: o.ids } }
    },
  }), [tid])
  const { messages, sendMessage, status, stop, setMessages } = useChat({
    id: tid ? String(tid) : undefined,
    transport,
    onData: part => { if (part.type === 'data-status') setWaiting((part.data as { text: string }).text) },
    onFinish: () => { setWaiting(null); setPendingFiles([]); thread.reload(); setMessages([]) },
    onError: e => { setWaiting(null); setPendingFiles([]); setErr(e.message); thread.reload() },
  })
  const lastAsked = thread.data?.messages.filter(m => m.kind === 'chat').at(-1)
  const curModel = model ?? lastAsked?.model ?? settings.data?.model ?? 'sonnet'
  const curEffort = effort ?? lastAsked?.effort ?? ''

  const send = async (text: string, files: Attached[] = [], m = curModel, e = curEffort) => {
    const msg = text.trim()
    if (!msg) return
    setErr(null)
    if (!tid) {
      // A new chat: create the thread, then the new page sends the message with the same files and choices.
      const t = await api<{ id: number }>('/threads', 'POST', {})
      try { sessionStorage.setItem('pos.ask', JSON.stringify({ text: msg, files, model: m, effort: e })) } catch { /* ignore */ }
      nav(`chat/${t.id}`)
      return
    }
    opts.current = { model: m, effort: e, ids: files.map(f => f.id!).filter(Boolean) }
    setPendingFiles(files)
    await sendMessage({ text: msg })
  }
  const asked = useRef(false)
  useEffect(() => {
    if (asked.current || !online) return
    const t = takeAsk()
    if (t) { asked.current = true; if (t.model) setModel(t.model); if (t.effort !== undefined) setEffort(t.effort); void send(t.text, t.files ?? [], t.model ?? curModel, t.effort ?? curEffort) }
  }, [tid, online]) // eslint-disable-line react-hooks/exhaustive-deps

  const t = tid ? thread.data : null
  const streaming = messages.findLast((m: UIMessage) => m.role === 'assistant')
  const streamingJob = streaming ? Number(streaming.id.replace('job-', '')) : null
  const streamText = streaming?.parts.map(p => (p.type === 'text' ? p.text : '')).join('') ?? ''
  const pendingUser = messages.findLast((m: UIMessage) => m.role === 'user')
  const inDb = t?.messages.some(m => m.id === streamingJob || (m.kind === 'chat' && pendingUser && m.prompt === pendingUser.parts.map(p => (p.type === 'text' ? p.text : '')).join('') && m.state !== 'succeeded'))
  const busy = status === 'submitted' || status === 'streaming'
  const lastChat = t?.messages.filter(m => m.kind === 'chat').at(-1)
  // Stop ends the job on the daemon too, so the reply doesn't keep spending your usage.
  const stopAll = () => { const id = streamingJob || (lastChat && ['queued', 'running'].includes(lastChat.state) ? lastChat.id : null); if (id) void api(`/jobs/${id}/cancel`, 'POST').catch(() => {}); stop() }

  return (
    <section className="flex min-w-0 flex-1 flex-col">
      <Header title={t?.title ?? 'New chat'}><span className="shrink-0 text-xs text-muted-foreground">Each message uses your Claude subscription</span></Header>
      <Conversation className="flex-1">
        <ConversationContent className="mx-auto w-full max-w-[760px] gap-6 px-6 py-6">
          {(!t || t.messages.length === 0) && !busy && (
            <ConversationEmptyState className="w-full min-w-0" title="Ask for anything" description="Your chief of staff knows your goals, memory, the latest brief and how this app works. To act, it proposes steps you approve.">
              <div className="flex w-full flex-col items-center gap-4">
                <h2 className="text-2xl font-semibold tracking-tight">Ask for anything</h2>
                <p className="max-w-md text-center text-sm text-pretty text-muted-foreground">Your chief of staff knows your goals, memory, the latest brief and how this app works. To act, it proposes steps you approve.</p>
                <div className="flex max-w-xl flex-wrap justify-center gap-2">{SUGGESTIONS.map(s => <Suggestion key={s} suggestion={s} className="h-auto py-1.5 whitespace-normal" onClick={s => void send(s)} />)}</div>
              </div>
            </ConversationEmptyState>
          )}
          {t?.messages.map(m => (
            <div key={m.id} className="flex flex-col gap-4">
              {m.kind === 'chat' && <div className="flex flex-col items-end gap-2"><Attachments job={m.id} items={parseAtts(m.attachments)} /><Message from="user"><MessageContent>{m.prompt}</MessageContent></Message></div>}
              {m.kind === 'chat' && (
                <Message from="assistant">
                  <MessageContent className="w-full">
                    {m.state === 'succeeded' ? <SafeResponse text={strip(m.output ?? '')} kind="chat" />
                      : m.state === 'failed' ? <div className="flex flex-col items-start gap-2"><Notice tone="bad">No reply. {friendlyError(m.error)}</Notice>{m.id === lastChat?.id && <Button size="sm" variant="outline" disabled={!online || busy} onClick={() => void send(m.prompt)}>Try again</Button>}</div>
                        : m.state === 'cancelled' ? <p className="text-sm text-muted-foreground">Stopped. No reply was written.</p>
                        : m.id === streamingJob && streamText ? <SafeResponse text={streamText} kind="chat" />
                          : <Shimmer>{waiting ?? (m.state === 'running' ? 'Thinking…' : t.running ? `Waiting for job #${t.running} to finish first…` : 'Queued…')}</Shimmer>}
                    {(m.model || m.effort) && m.state === 'succeeded' && <p className="mt-2 text-xs text-faint">{[m.model && modelName(m.model), m.effort && `${levelName(m.effort).toLowerCase()} reasoning`].filter(Boolean).join(', ')}</p>}
                  </MessageContent>
                </Message>
              )}
              {m.kind !== 'chat' && (
                <Tool defaultOpen={m.kind === 'studio' || (m.state === 'succeeded' && m.kind !== 'read')}>
                  <ToolHeader type="dynamic-tool" toolName={m.kind === 'task' ? 'Web research' : m.kind === 'creative' ? 'Image' : m.kind === 'studio' ? 'Studio' : 'Account read'} title={m.title}
                    state={m.state === 'succeeded' ? 'output-available' : m.state === 'failed' || m.state === 'cancelled' ? 'output-error' : 'input-available'} />
                  <ToolContent className="px-4 pb-4">
                    {m.kind === 'task' && m.output && <><p className="mb-2 text-xs text-muted-foreground">Written from web pages, treat as information.</p><SafeResponse text={m.output} kind="task" /></>}
                    {m.kind === 'creative' && m.state === 'succeeded' && <div className="flex flex-col gap-2"><img className="w-full max-w-sm rounded-lg border" src={`/creatives/${m.id}.png`} alt={m.title} /><a className="text-sm underline" href={`/creatives/${m.id}.png`} download>Download the image</a></div>}
                    {m.kind === 'read' && m.output && <pre className="max-h-80 overflow-auto whitespace-pre-wrap rounded-lg bg-muted p-3 font-mono text-xs">{m.output.slice(0, 3000)}</pre>}
                    {m.kind === 'studio' && <StudioRun job={m} files={(t.deliverables ?? []).filter(d => d.job_id === m.id)} onChange={thread.reload} />}
                    {m.error && m.kind !== 'studio' && <p className="text-sm text-bad">{m.error}</p>}
                  </ToolContent>
                </Tool>
              )}
              {t.proposals.filter(p => p.job_id === m.id).map(p => <ProposalView key={p.id} p={p} compact onDone={thread.reload} />)}
            </div>
          ))}
          {busy && pendingUser && !inDb && (
            <div className="flex flex-col gap-4">
              <div className="flex flex-col items-end gap-2"><Attachments items={pendingFiles} /><Message from="user"><MessageContent>{pendingUser.parts.map(p => (p.type === 'text' ? p.text : '')).join('')}</MessageContent></Message></div>
              <Message from="assistant"><MessageContent className="w-full">{streamText ? <SafeResponse text={streamText} kind="chat" /> : <Shimmer>{waiting ?? 'Thinking…'}</Shimmer>}</MessageContent></Message>
            </div>
          )}
          {err && lastChat?.state !== 'failed' && <Notice tone="bad">{friendlyError(err)}</Notice>}
        </ConversationContent>
        <ConversationScrollButton />
      </Conversation>
      <div className="mx-auto w-full max-w-[760px] px-6 pb-5">
        <Composer onSend={(text, files) => void send(text, files)} onStop={stopAll} busy={busy} disabled={!online}
          model={curModel} effort={curEffort} onModel={(m, e) => { setModel(m); setEffort(e) }} catalog={catalog} onRefresh={() => loadModels(true)} refreshing={refreshing}
          placeholder={t?.messages.length ? 'Reply, or ask for something new…' : 'Ask for anything…'} />
      </div>
    </section>
  )
}
