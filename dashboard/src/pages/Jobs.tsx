import { useEffect, useState } from 'react'
import { Plus } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table'
import { Textarea } from '@/components/ui/textarea'
import { api, ago, dayLabel, DEPARTMENT, fmt, type Job } from '../api'
import type { PageProps } from '../App'
import { step, useListKeys } from '../keys'
import { FullJob } from './Home'
import { Column, GroupLabel, Header, ListItem } from '../shell'
import { Act, Dot, Empty, Section, Segmented, useFetch } from '../ui'

const ST: Record<string, [string, 'run' | 'faint' | 'bad' | 'ok']> = { running: ['Running', 'run'], queued: ['Queued', 'faint'], failed: ['Failed', 'bad'], succeeded: ['Done', 'ok'], cancelled: ['Cancelled', 'faint'] }
const DEPTS = ['Executive', 'Business and growth', 'Personal brand', 'Engineering', 'Career', 'Innovation', 'Tasks you started']
const isDone = (j: Job) => ['succeeded', 'cancelled'].includes(j.state) || (j.state === 'failed' && !!j.dismissed_at)

export default function Jobs({ tick, nav, param }: PageProps) {
  const tab = param === 'history' ? 'history' : 'queue'
  const jobs = useFetch<Job[]>('/jobs?limit=300', tick)
  const fromUrl = param && /^\d+$/.test(param) ? Number(param) : null
  const [sel, setSel] = useState<number | null>(fromUrl)
  useEffect(() => { if (fromUrl !== null) { setSel(fromUrl); setNewTask(false) } }, [fromUrl]) // links and Ctrl+K while already here
  const [newTask, setNewTask] = useState(param === 'new')
  useEffect(() => { if (param === 'new') { setNewTask(true); setSel(null) } }, [param])
  const [dept, setDept] = useState<string | null>(null)
  const mine = (jobs.data ?? []).filter(j => !j.thread_id) // chat steps live in their thread
  // A chat message opened by id (Today tile, Ctrl+K) belongs in its conversation, not here.
  useEffect(() => { const t = (jobs.data ?? []).find(j => j.id === sel)?.thread_id; if (t) nav(`chat/${t}`) }, [sel, jobs.data, nav])
  const now = Date.now() / 1000
  const isScheduled = (j: Job) => j.state === 'queued' && !!j.not_before && j.not_before > now
  const all = mine.filter(j => !dept || DEPARTMENT[j.kind] === dept)
  const inTab = (j: Job) => (tab === 'queue' ? !isDone(j) : isDone(j))
  const deptCount = (d: string | null) => mine.filter(j => inTab(j) && (!d || DEPARTMENT[j.kind] === d)).length
  const doneHere = all.filter(isDone).length
  const queue = [['Running', all.filter(j => j.state === 'running')], ['Needs attention', all.filter(j => j.state === 'failed' && !j.dismissed_at)], ['Scheduled', all.filter(isScheduled)], ['Queued', all.filter(j => j.state === 'queued' && !isScheduled(j))]] as const
  const done = all.filter(isDone)
  const ordered = tab === 'queue' ? queue.flatMap(([, l]) => l) : done
  useListKeys(d => setSel(s => Number(step(ordered.map(j => String(j.id)), s === null ? null : String(s), d)) || null), () => { setSel(null); setNewTask(false) })
  const row = (j: Job) => {
    const [label, tone] = ST[j.state] ?? [j.state, 'faint']
    return (
      <TableRow key={j.id} role="button" tabIndex={0} className="cursor-pointer" data-state={sel === j.id ? 'selected' : undefined} onClick={() => { setSel(j.id); setNewTask(false) }} onKeyDown={e => e.key === 'Enter' && setSel(j.id)}>
        <TableCell className="pl-5"><span className="flex items-center gap-2"><Dot tone={tone} />{label}</span></TableCell>
        <TableCell className="max-w-0 truncate font-medium">{j.title}{j.state === 'failed' && j.attempts > 1 ? <span className="font-normal text-muted-foreground">, failed {j.attempts} times</span> : null}</TableCell>
        <TableCell className="whitespace-nowrap text-muted-foreground">{DEPARTMENT[j.kind] ?? j.kind}</TableCell>
        <TableCell className="whitespace-nowrap text-muted-foreground">{isScheduled(j) ? `for ${fmt(j.not_before)}` : !j.started_at ? 'not started' : ago(j.started_at) === 'now' ? 'just now' : `${ago(j.started_at)} ago`}</TableCell>
        <TableCell className="w-20 pr-4 text-right">{isScheduled(j) && <button type="button" className="text-xs underline" onClick={e => { e.stopPropagation(); void api(`/jobs/${j.id}/cancel`, 'POST').then(() => jobs.reload?.()) }}>Cancel</button>}</TableCell>
      </TableRow>
    )
  }
  const head = <TableHeader><TableRow><TableHead className="w-32 pl-5">Status</TableHead><TableHead>Job</TableHead><TableHead className="w-44">Department</TableHead><TableHead className="w-28">Started</TableHead><TableHead className="w-20" /></TableRow></TableHeader>
  let lastDay = ''
  return (
    <>
      <Column title="Jobs" actions={<Button variant="outline" size="icon" className="size-8" aria-label="New task" onClick={() => { setNewTask(true); setSel(null) }}><Plus className="size-4" /></Button>}>
        <Segmented label="Jobs view" className="mx-3 mb-2" value={tab} onChange={v => nav(v === 'queue' ? 'jobs' : 'jobs/history')} options={[['queue', 'Queue'], ['history', 'History']]} />
        <GroupLabel>Departments</GroupLabel>
        <ListItem title="Everything" selected={!dept} meta={String(deptCount(null))} onClick={() => setDept(null)} />
        {DEPTS.map(d => <ListItem key={d} title={d} selected={dept === d} meta={String(deptCount(d))} onClick={() => setDept(d)} />)}
        <div className="mt-3 border-t px-4 pt-3"><a className="text-sm text-muted-foreground underline underline-offset-4 hover:text-foreground" href="#/settings/schedules">Change schedules</a></div>
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb={dept ?? undefined} title={tab === 'queue' ? 'Queue' : 'History'}><Button variant="outline" size="sm" onClick={() => { setNewTask(true); setSel(null) }}><Plus className="size-4" />New task</Button></Header>
        <div className="flex-1 overflow-auto">
          <Section f={jobs}>{() => tab === 'queue'
            ? (queue.every(([, l]) => l.length === 0)
              ? <Empty title={dept ? `No ${dept} jobs running or waiting.` : 'Nothing running or waiting.'}>{dept && doneHere > 0
                  ? <><button type="button" className="underline" onClick={() => nav('jobs/history')}>Show its {doneHere} finished {doneHere === 1 ? 'job' : 'jobs'}</button>, or <button type="button" className="underline" onClick={() => setDept(null)}>show every department</button>.</>
                  : <>Scheduled jobs start when they are due. <button type="button" className="underline" onClick={() => setNewTask(true)}>Add a task</button> or see the <a className="underline" href="#/settings/schedules">schedules</a>.</>}</Empty>
              : <Table className="table-fixed">{head}<TableBody>{queue.map(([name, l]) => l.length > 0 && [
                <TableRow key={name} className="hover:bg-transparent"><TableCell colSpan={5} className="pt-4 pl-5 text-[12.5px] font-medium text-faint">{name} {l.length}</TableCell></TableRow>, ...l.map(row)])}</TableBody></Table>)
            : done.length === 0 ? <Empty title={dept ? `No finished ${dept} jobs yet.` : 'No finished jobs yet.'}>{dept && <button type="button" className="underline" onClick={() => setDept(null)}>Show every department</button>}</Empty> : <Table className="table-fixed">{head}<TableBody>{done.map(j => {
              const d = dayLabel(j.finished_at ?? j.created_at)
              const h = d !== lastDay ? (lastDay = d, <TableRow key={'d' + d} className="hover:bg-transparent"><TableCell colSpan={5} className="pt-4 pl-5 text-[12.5px] font-medium text-faint">{d}</TableCell></TableRow>) : null
              return [h, row(j)]
            })}</TableBody></Table>}
          </Section>
        </div>
      </section>
      {(sel !== null || newTask) && (
        <aside aria-label={newTask ? 'New task' : 'Job details'} className="w-[400px] shrink-0 border-l bg-card">
          {newTask ? <NewTask onDone={id => { setNewTask(false); setSel(id); nav(`jobs/${id}`) }} /> : <FullJob key={sel} id={sel!} tick={tick} />}
        </aside>
      )}
    </>
  )
}

function NewTask({ onDone }: { onDone: (id: number) => void }) {
  const [prompt, setPrompt] = useState('')
  const [urgent, setUrgent] = useState(false)
  return (
    <div className="flex h-full flex-col">
      <div className="flex-1 overflow-auto p-5">
        <p className="text-sm text-muted-foreground">Runs with web search only</p>
        <h2 className="mt-1 mb-3 text-xl font-semibold tracking-tight">New task</h2>
        <p className="mb-3 text-sm text-muted-foreground">The task sees what you write here and your public profile, nothing else. It can't read your goals, memory, email or files. For those, use Chat.</p>
        <Textarea rows={6} autoFocus value={prompt} onChange={e => setPrompt(e.target.value)} placeholder="Compare the pricing of the five largest influencer marketplaces" aria-label="What should the task do?" />
        <label className="mt-3 flex items-center gap-2 text-sm"><input type="checkbox" checked={urgent} onChange={e => setUrgent(e.target.checked)} /> Run before everything else</label>
      </div>
      <div className="flex items-center gap-3 border-t p-4"><Act variant="default" onRun={() => api<{ id: number }>('/jobs', 'POST', { prompt, urgent }).then(r => onDone(r.id))}>Add task</Act><span className="text-xs text-muted-foreground">Uses your Claude subscription. It starts as soon as nothing else is running.</span></div>
    </div>
  )
}
