import { useState } from 'react'
import { Search } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { clock, dayLabel, type LogEvent } from '../api'
import type { PageProps } from '../App'
import { eventText, Header } from '../shell'
import { Dot, Empty, Section, useFetch } from '../ui'

// Event kind -> verb, tone and filter. Unknown kinds fall back to "System" so nothing is hidden by accident.
const VERB: Record<string, [string, 'ok' | 'bad' | 'run' | 'needs' | 'faint', string]> = {
  queued: ['Queued', 'faint', 'system'], running: ['Started', 'run', 'system'], succeeded: ['Finished', 'ok', 'auto'], failed: ['Failed', 'bad', 'failed'],
  retry: ['Retrying', 'needs', 'auto'], interrupted: ['Interrupted', 'needs', 'failed'], cancelled: ['Cancelled', 'faint', 'you'], rate_limited: ['Rate limited', 'needs', 'failed'],
  scored: ['You scored', 'run', 'you'], proposal_accepted: ['You accepted', 'run', 'you'], proposal_rejected: ['Rejected a proposal', 'needs', 'failed'],
  action_approved: ['You approved', 'run', 'you'], action_done: ['Posted', 'ok', 'you'], action_failed: ['Post failed', 'bad', 'failed'], action_unknown: ['Post unclear', 'bad', 'failed'],
  action_missed: ['Post missed', 'bad', 'failed'], action_cancelled: ['You cancelled', 'faint', 'you'], action_resolved: ['You resolved', 'faint', 'you'],
  opportunity: ['You tracked', 'run', 'you'], files: ['You edited', 'run', 'you'], settings: ['You changed', 'run', 'you'], connections: ['Connecting', 'faint', 'you'],
  topic_paused: ['Paused a topic', 'needs', 'auto'], topic_unpaused: ['You unpaused', 'faint', 'you'], scheduler: ['Scheduler', 'faint', 'system'], daemon: ['Daemon', 'faint', 'system'], tools: ['Actions', 'faint', 'system'],
}
const FILTERS = [['all', 'Outcomes'], ['auto', 'Done on its own'], ['you', 'Done by you'], ['failed', 'Problems'], ['system', 'Every step']] as const

export default function Timeline({ tick }: PageProps) {
  const events = useFetch<LogEvent[]>('/events', tick)
  const [filter, setFilter] = useState<string>('all')
  const [q, setQ] = useState('')
  const rows = (events.data ?? []).filter(e => {
    const f = VERB[e.kind]?.[2] ?? 'system'
    if (filter === 'all' ? f === 'system' : f !== filter) return false // "Everything" leaves system noise out
    return !q.trim() || `${e.kind} ${e.message}`.toLowerCase().includes(q.trim().toLowerCase())
  })
  let lastDay = ''
  return (
    <section className="flex min-w-0 flex-1 flex-col">
      <Header title="Timeline">
        <label className="flex h-9 w-80 items-center gap-2 rounded-lg border px-3 text-muted-foreground focus-within:border-ring"><Search className="size-4" /><input value={q} onChange={e => setQ(e.target.value)} placeholder="Search everything that happened" aria-label="Search the timeline" className="flex-1 bg-transparent text-sm text-foreground outline-none placeholder:text-faint" /></label>
      </Header>
      <div className="flex gap-2 border-b px-5 py-3" role="group" aria-label="Filter">
        {FILTERS.map(([id, label]) => <Button key={id} size="sm" variant={filter === id ? 'secondary' : 'ghost'} aria-pressed={filter === id} onClick={() => setFilter(id)}>{label}</Button>)}
      </div>
      <div className="flex-1 overflow-auto">
        <div className="mx-auto max-w-4xl px-5 pb-8">
          <Section f={events}>{() => rows.length === 0 ? <Empty title={q ? 'Nothing matches that search.' : 'Nothing here yet.'}>{q ? 'Try fewer words, or another filter.' : 'Everything the system does, and everything you approve, is recorded here.'}</Empty> : rows.map(e => {
            const d = dayLabel(e.ts)
            const head = d !== lastDay ? (lastDay = d, <h2 key={'d' + d} className="pt-6 pb-2 text-[13px] font-medium text-muted-foreground">{d}</h2>) : null
            const [verb, tone] = VERB[e.kind] ?? [e.kind, 'faint']
            return [head, (
              <div key={e.id} className="grid grid-cols-[72px_150px_1fr] items-baseline gap-3 border-b py-2.5 text-sm">
                <time className="text-xs whitespace-nowrap text-muted-foreground tabular-nums">{clock(e.ts)}</time>
                <span className="flex items-center gap-2 text-muted-foreground"><Dot tone={tone} />{verb}</span>
                <span className="min-w-0">{eventText(e)}{e.job_id ? <> <a className="text-xs text-muted-foreground underline" href={`#/jobs/${e.job_id}`}>job #{e.job_id}</a></> : null}</span>
              </div>
            )]
          })}</Section>
          {events.data && events.data.length >= 200 && <p className="pt-3 text-xs text-faint">Showing the latest 200 events.</p>}
        </div>
      </div>
    </section>
  )
}
