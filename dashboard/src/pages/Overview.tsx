import { useEffect, useMemo, useState } from 'react'
import type { Edge as FlowEdge, Node as FlowNode, NodeProps } from '@xyflow/react'
import { Brain, Calendar, Briefcase, Code2, GitBranch, Globe, Inbox, Lightbulb, Mail, Megaphone, NotebookText, Send, Sun } from 'lucide-react'
import { Canvas } from '@/components/ai-elements/canvas'
import { Controls } from '@/components/ai-elements/controls'
import { Edge } from '@/components/ai-elements/edge'
import { Node, NodeContent, NodeDescription, NodeFooter, NodeHeader, NodeTitle } from '@/components/ai-elements/node'
import { Button } from '@/components/ui/button'
import { Progress } from '@/components/ui/progress'
import { cn } from '@/lib/utils'
import { api, ago, type Action, type Job, type Opportunity } from '../api'
import type { PageProps } from '../App'
import { appName, Header } from '../shell'
import { Dot, Kbd, useFetch } from '../ui'
import { hintFor } from '../shortcuts'

type Tone = 'needs' | 'ok' | 'bad' | 'run' | 'faint'
interface CardData extends Record<string, unknown> { icon: typeof Mail; title: string; sub: string; tone?: Tone; status?: string; meta?: string; progress?: number; href: string; inOut: [boolean, boolean] }

/** One card node: AI Elements Node with real state. Clicking opens the related page. */
function CardNode({ data }: NodeProps<FlowNode<CardData>>) {
  const I = data.icon
  return (
    <a href={data.href} className="block cursor-pointer">
      <Node handles={{ target: data.inOut[0], source: data.inOut[1] }}
        className={cn('w-56 rounded-2xl shadow-lg transition-colors hover:border-foreground/40', data.tone === 'run' && 'border-run', data.tone === 'bad' && 'border-bad', data.tone === 'needs' && 'border-needs')}>
        <NodeHeader className="flex-row items-center gap-3 rounded-t-2xl border-b-0 bg-transparent">
          <span className="grid size-8 place-items-center rounded-lg bg-muted"><I className="size-4" /></span>
          <div className="min-w-0"><NodeTitle className="text-sm">{data.title}</NodeTitle><NodeDescription className="truncate text-xs">{data.sub}</NodeDescription></div>
        </NodeHeader>
        {data.progress !== undefined && <NodeContent className="px-3 pb-2"><Progress value={data.progress} className="h-1" /></NodeContent>}
        {(data.status || data.meta) && (
          <NodeFooter className="flex justify-between rounded-b-2xl border-t bg-transparent px-3 py-2 text-xs text-muted-foreground">
            <span className="flex items-center gap-1.5">{data.tone && <Dot tone={data.tone} />}{data.status}</span><span>{data.meta}</span>
          </NodeFooter>
        )}
      </Node>
    </a>
  )
}
const nodeTypes = { card: CardNode }
const edgeTypes = { animated: Edge.Animated, temporary: Edge.Temporary }

const DEPTS: { name: string; icon: typeof Mail; kinds: string[]; sub: string }[] = [
  { name: 'Executive', icon: Sun, kinds: ['brief', 'weekly_review'], sub: 'Brief, weekly review' },
  { name: 'Business and growth', icon: Globe, kinds: ['research'], sub: 'Research topics' },
  { name: 'Personal brand', icon: Megaphone, kinds: ['drafts', 'github_profile'], sub: 'Drafts, profile' },
  { name: 'Engineering', icon: Code2, kinds: ['eng_review'], sub: 'Repo review' },
  { name: 'Career', icon: Briefcase, kinds: ['career'], sub: 'Career review' },
  { name: 'Innovation', icon: Lightbulb, kinds: ['ideas'], sub: 'New ideas' },
]
const SOURCES: { id: string; icon: typeof Mail; title: string; feeds: number[] }[] = [
  { id: 'gmail', icon: Mail, title: 'Gmail', feeds: [0] }, { id: 'googlecalendar', icon: Calendar, title: 'Calendar', feeds: [0] },
  { id: 'notion', icon: NotebookText, title: 'Notion', feeds: [1] }, { id: 'github', icon: GitBranch, title: 'GitHub', feeds: [2, 3, 4] },
]

export default function Overview({ tick, status, needs, assistant, nav }: PageProps) {
  const jobs = useFetch<Job[]>('/jobs?limit=300', tick)
  const actions = useFetch<Action[]>('/actions', tick)
  const opps = useFetch<Opportunity[]>('/opportunities', tick)
  const [conns, setConns] = useState<Record<string, { connected: boolean }> | null>(null)
  useEffect(() => { api<Record<string, { connected: boolean }>>('/connections').then(setConns, () => setConns({})) }, [])

  const { nodes, edges, present } = useMemo(() => {
    const all = jobs.data ?? []
    const nodes: FlowNode<CardData>[] = []
    const edges: FlowEdge[] = []
    // The four built-in sources, plus any other app you connected (social apps feed Personal brand).
    const srcs = [...SOURCES, ...Object.entries(conns ?? {}).filter(([k, v]) => v.connected && !SOURCES.some(s => s.id === k))
      .map(([k]) => ({ id: k, icon: ['linkedin', 'reddit', 'twitter'].includes(k) ? Send : Globe, title: appName(k), feeds: ['linkedin', 'reddit', 'twitter'].includes(k) ? [2] : [0] }))]
    const gap = srcs.length > 4 ? 150 : 200
    srcs.forEach((s, i) => {
      const on = conns?.[s.id]?.connected
      nodes.push({ id: `s-${s.id}`, type: 'card', position: { x: 0, y: 60 + i * gap }, data: { icon: s.icon, title: s.title, sub: !conns ? 'checking…' : on ? 'connected' : 'not connected', href: '#/settings/accounts', inOut: [false, true], tone: on ? undefined : 'faint' } })
    })
    DEPTS.forEach((d, i) => {
      const mine = all.filter(j => d.kinds.includes(j.kind) && !j.thread_id)
      const running = mine.find(j => j.state === 'running')
      const last = mine.find(j => j.finished_at)
      const failed = last?.state === 'failed'
      const tone: Tone = running ? 'run' : failed ? 'bad' : last ? 'ok' : 'faint'
      nodes.push({ id: `d-${i}`, type: 'card', position: { x: 340, y: i * 160 }, data: {
        icon: d.icon, title: d.name, sub: d.sub, tone, href: running ? `#/jobs/${running.id}` : last ? `#/jobs/${last.id}` : '#/jobs', inOut: [true, true],
        status: running ? 'running' : last ? `${failed ? 'failed' : 'done'} ${ago(last.finished_at)}` : 'not run yet',
        meta: mine.filter(j => j.state === 'queued').length ? `${mine.filter(j => j.state === 'queued').length} queued` : undefined,
        progress: running ? 60 : undefined,
      } })
    })
    srcs.forEach(s => s.feeds.forEach(t => edges.push({ id: `e-s-${s.id}-${t}`, source: `s-${s.id}`, target: `d-${t}`, type: 'temporary' })))
    const decide = needs.filter(n => n.group === 0).length, read = needs.filter(n => n.group === 2).length, broken = needs.filter(n => n.group === 1).length
    const scheduled = (actions.data ?? []).filter(a => a.state === 'scheduled')
    const openOpps = (opps.data ?? []).filter(o => o.status === 'new' || o.status === 'validating')
    const outs: [string, typeof Mail, string, string, string, Tone | undefined][] = [
      ['needs', Inbox, 'Needs you', needs.length ? `${decide} to decide, ${read} to read${broken ? `, ${broken} broken` : ''}` : 'All clear', '#/home', needs.length ? 'needs' : undefined],
      ['posts', Send, 'Posts', scheduled.length ? `${scheduled.length} scheduled` : 'Nothing scheduled', '#/inbox/posts', undefined],
      ['memory', Brain, 'Memory', 'Facts and decisions', '#/settings/goals', undefined],
      ['opps', Lightbulb, 'Opportunities', openOpps.length ? `${openOpps.length} open` : 'None open', '#/opportunities', undefined],
    ]
    outs.forEach(([id, icon, title, sub, href, tone], i) => nodes.push({ id: `o-${id}`, type: 'card', position: { x: 700, y: 80 + i * 220 }, data: { icon, title, sub, href, tone, inOut: [true, false] } }))
    // Results flow to Needs you (animated when something waits there), drafts to Posts, reviews to Memory, ideas to Opportunities.
    const flow: [number, string][] = [[0, 'needs'], [1, 'needs'], [3, 'needs'], [2, 'posts'], [0, 'memory'], [5, 'opps'], [1, 'opps']]
    flow.forEach(([d, o]) => edges.push({ id: `e-d${d}-${o}`, source: `d-${d}`, target: `o-${o}`, type: o === 'needs' && needs.length ? 'animated' : 'temporary' }))
    return { nodes, edges, present: new Set(nodes.map(n => n.data.tone).filter(Boolean)) }
  }, [jobs.data, actions.data, opps.data, conns, needs])

  return (
    <>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Personal OS" title="Overview">
          <Button variant="outline" size="sm" className="w-72 justify-start text-muted-foreground" onClick={() => dispatchEvent(new KeyboardEvent('keydown', { key: 'k', ctrlKey: true }))}>Search or run a command<span className="flex-1" /><Kbd k={hintFor('palette')} /></Button>
          <Button size="sm" onClick={() => nav('jobs/new')}>New task</Button>
        </Header>
        <div className="relative flex-1" aria-label="How work flows: sources feed departments, departments feed what needs you">
          <Canvas nodes={nodes} edges={edges} nodeTypes={nodeTypes} edgeTypes={edgeTypes} onNodeClick={(_, n) => nav((n.data as CardData).href.slice(2))} nodesDraggable={false} nodesFocusable={false} edgesFocusable={false} nodesConnectable={false} elementsSelectable={false} fitView fitViewOptions={{ padding: 0.15 }} proOptions={{ hideAttribution: true }}>
            <Controls showInteractive={false} />
          </Canvas>
          <div className="pointer-events-none absolute top-3 left-4 flex gap-2 text-xs">
            {([['run', 'running'], ['needs', 'waiting for you'], ['bad', 'failed']] as const).filter(([t]) => present.has(t)).map(([t, l]) => <span key={t} className="flex items-center gap-1.5 rounded-full border bg-card px-2.5 py-1"><Dot tone={t} />{l}</span>)}
          </div>
          {status?.gate && <div className="absolute right-4 bottom-4 max-w-sm rounded-xl border bg-card px-3 py-2 text-xs text-muted-foreground">Background work is paused: {status.gate}</div>}
        </div>
      </section>
      {assistant}
    </>
  )
}
