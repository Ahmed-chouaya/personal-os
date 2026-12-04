import { useEffect, useState } from 'react'
import { Inbox as InboxIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { ago, api, DEPARTMENT, type IssuePage, type Job } from '../api'
import type { PageProps } from '../App'
import { GROUPS, PROPOSAL_COPY, type Need } from '../logic'
import { step, useListKeys } from '../keys'
import { JobTrace, PostProblem, ProposalView, ResultView } from '../parts'
import { Column, GroupLabel, Header, ListItem } from '../shell'
import { Skeleton } from '@/components/ui/skeleton'
import { friendlyError, Kbd, Segmented, useFetch } from '../ui'
import { hintFor } from '../shortcuts'

const LAST_SEEN = 'pos.lastSeen'

const KIND_LABEL: Record<string, (p: Need['proposal'] & object) => string> = {
  create_issue: p => `Issue for an agent: ${String((p.payload as { title?: string }).title ?? '')}`,
  research: () => 'Web research', memory: () => 'Save to memory', creative: () => 'Make an image',
  read: p => `Read ${String(p.payload.slug ?? 'an account')}`, post: p => `${p.payload.platform === 'x' ? 'X' : p.payload.platform === 'reddit' ? 'Reddit' : 'LinkedIn'} post`,
}
const payloadLine = (p: NonNullable<Need['proposal']>) => String(p.payload.query ?? p.payload.text ?? p.payload.brief ?? p.payload.slug ?? '').replace(/\s+/g, ' ')

/** List rows show what you decide on (the query, the line, the post), so items can be told apart without opening them. */
export function needText(n: Need): { q: string; s: string; tone: 'needs' | 'bad' | 'run' } {
  if (n.proposal) return { q: payloadLine(n.proposal) || PROPOSAL_COPY[n.proposal.kind].q(n.proposal), s: `${KIND_LABEL[n.proposal.kind]?.(n.proposal) ?? n.proposal.kind}, from “${n.proposal.thread_title ?? 'chat'}”`, tone: 'needs' }
  if (n.action) return { q: n.action.state === 'missed' ? `A ${n.action.platform} post missed its time` : `Did your ${n.action.platform} post go out?`, s: n.action.text.slice(0, 90), tone: 'bad' }
  if (n.autopilot) return { q: `${n.autopilot.kind} paused`, s: n.autopilot.paused_reason ?? 'Turn it back on when you are ready', tone: 'bad' }
  const j = n.job!
  if (n.kind === 'failed') return { q: `${j.title} failed`, s: friendlyError(j.error) || 'See the details for why', tone: 'bad' }
  return { q: j.title, s: DEPARTMENT[j.kind] ?? j.kind, tone: 'run' }
}

export default function Home({ tick, nav, status, needs, needsReady, assistant }: PageProps) {
  const [since] = useState(() => { try { return Number(localStorage.getItem(LAST_SEEN)) || Math.floor(Date.now() / 1000) - 86400 } catch { return Math.floor(Date.now() / 1000) - 86400 } })
  const counts = useFetch<{ counts: Record<string, number> }>(`/events?since=${since}`, tick)
  const review = useFetch<IssuePage>('/issues?status=in_review&limit=20', tick)
  useEffect(() => {
    const save = () => { try { localStorage.setItem(LAST_SEEN, String(Math.floor(Date.now() / 1000))) } catch { /* private window */ } }
    addEventListener('pagehide', save) // closing the tab while here also counts as leaving
    return () => { removeEventListener('pagehide', save); save() }
  }, [])
  const [filter, setFilter] = useState<'all' | 'decide' | 'wrong' | 'read'>('all')
  const shown = needs.filter(n => filter === 'all' || n.group === { decide: 0, wrong: 1, read: 2 }[filter])
  const count = (g: number) => needs.filter(n => n.group === g).length
  const [sel, setSel] = useState<string | null>(null)
  // Open the top item by default so the page is never blank; single-key actions still need an explicit pick (J/K or click).
  const selected = shown.find(n => n.key === sel) ?? shown[0] ?? null
  const picked = selected !== null && selected.key === sel
  useListKeys(d => setSel(s => step(shown.map(n => n.key), s, d)), () => setSel(null))
  const c = counts.data?.counts ?? {}
  const ran = (c.succeeded ?? 0) + (c.failed ?? 0)

  let groupShown = -1
  return (
    <>
      <Column title="Needs you">
        {review.data && review.data.items.length > 0 && (
          <div className="border-b pb-2">
            <GroupLabel count={review.data.items.length}>Runs to review</GroupLabel>
            {review.data.items.map(i => <ListItem key={i.id} title={i.title} sub={`${i.key} · finished, waiting for you`} href={`#/work/${i.id}`} tone="needs" />)}
          </div>
        )}
        <Segmented label="Show" className="mx-3 mb-2" value={filter} onChange={setFilter}
          options={[['all', `All ${needs.length}`], ['decide', `Decide ${count(0)}`], ...(count(1) ? [['wrong', `Problems ${count(1)}`] as ['wrong', string]] : []), ['read', `Read ${count(2)}`]]} />
        {!needsReady && <div className="grid gap-2 px-3 pt-2" aria-busy="true">{[0, 1, 2, 3].map(i => <Skeleton key={i} className="h-12 w-full" />)}</div>}
        {needsReady && shown.length === 0 && <p className="px-4 py-6 text-sm text-muted-foreground">{needs.length ? 'Nothing in this filter.' : 'All clear.'}</p>}
        {shown.map(n => {
          const t = needText(n)
          const head = n.group !== groupShown ? (groupShown = n.group, <GroupLabel key={'g' + n.group} count={shown.filter(x => x.group === n.group).length}>{GROUPS[n.group]}</GroupLabel>) : null
          return [head, <ListItem key={n.key} selected={selected?.key === n.key} tone={t.tone} title={t.q} sub={t.s} meta={ago(n.at)} onClick={() => setSel(n.key)} />]
        })}
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header title={selected ? GROUPS[selected.group] : 'Needs you'}>
          {shown.length > 0 && <span className="text-sm text-muted-foreground">{selected ? `${shown.indexOf(selected) + 1} of ${shown.length}` : `${shown.length} waiting`}</span>}
          <Kbd k={hintFor('move.down')} /><Kbd k={hintFor('move.up')} />
        </Header>
        <div className="flex-1 overflow-auto">
          {!needsReady ? <div className="mx-auto grid max-w-[720px] gap-4 px-8 py-10" aria-busy="true"><Skeleton className="h-9 w-2/3" /><Skeleton className="h-28 w-full" /><Skeleton className="h-5 w-1/2" /></div> : selected?.autopilot ? (
            <div className="mx-auto flex max-w-[720px] flex-col gap-4 px-8 py-8">
              <h2 className="text-[28px] leading-9 font-semibold tracking-tight">{selected.autopilot.kind} paused</h2>
              <p className="text-muted-foreground">{selected.autopilot.paused_reason}. It stopped itself so it cannot keep failing in the background.</p>
              <div className="flex gap-2"><Button onClick={() => api(`/autopilots/${selected.autopilot!.id}/resume`, 'POST').then(() => location.reload())}>Turn it back on</Button><Button variant="outline" asChild><a href="#/settings/schedules">Schedules</a></Button></div>
            </div>
          ) : !selected ? (
            <div className="mx-auto flex max-w-xl flex-col items-start gap-6 px-8 py-16">
              <InboxIcon className="size-8 text-faint" />
              <div>
                <h2 className="text-[28px] leading-9 font-semibold tracking-tight">{needs.length ? `${needs.length} things need you` : 'Nothing needs you.'}</h2>
                <p className="mt-2 text-muted-foreground">{counts.data ? `${ran} jobs ran since you were last here${c.failed ? `, ${c.failed} failed` : ''}. ` : ''}{needs.length ? 'Pick one from the list, or press J.' : 'Results, approvals and failures will appear here.'}</p>
              </div>
              {status?.gate && <p className="rounded-xl border px-4 py-3 text-sm text-muted-foreground">Background work is paused: {status.gate}</p>}
              {!needs.length && <button className="text-sm underline" onClick={() => nav('chat/new')}>Ask the chat for something</button>}
            </div>
          ) : (
            <div className="mx-auto max-w-[720px] px-8 pt-8" key={selected.key}>
              {selected.proposal && <><h2 className="mb-6 text-[28px] leading-9 font-semibold tracking-tight text-balance">{PROPOSAL_COPY[selected.proposal.kind].q(selected.proposal)}</h2><ProposalView p={selected.proposal} active={picked} /></>}
              {selected.action && <PostProblem a={selected.action} />}
              {selected.kind === 'failed' && selected.job && <div className="mb-8 h-[70vh] rounded-2xl border"><FullJob id={selected.job.id} tick={tick} /></div>}
              {selected.kind === 'result' && selected.job && <div className="-mx-8 -mt-8"><ResultView key={selected.key} job={selected.job} active={picked} /></div>}
            </div>
          )}
        </div>
      </section>
      {assistant}
    </>
  )
}

/** The list endpoint omits steps; the detail endpoint adds them. */
export function FullJob({ id, tick }: { id: number; tick: number }) {
  const f = useFetch<Job>(`/jobs/${id}`, tick)
  if (!f.data) return <div className="p-6 text-sm text-muted-foreground">Loading…</div>
  return <JobTrace job={f.data} onChange={f.reload} />
}
