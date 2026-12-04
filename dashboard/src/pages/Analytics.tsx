import { useState } from 'react'
import type { Analytics } from '../api'
import type { PageProps } from '../App'
import { Column, GroupLabel, Header, ListItem } from '../shell'
import { Empty, Section, useFetch } from '../ui'

const RANGES: [string, string][] = [['7', '7 days'], ['30', '30 days'], ['90', '90 days']]
const money = (n: number) => n > 0 ? `$${n.toFixed(2)}` : '$0'

/** v5 analytics: bounded local-day counts over finished jobs. Never fetched on the live tick. */
export default function Analytics(_: PageProps) {
  const [days, setDays] = useState('30')
  const f = useFetch<Analytics>(`/analytics?days=${days}`, 0)
  const t = f.data?.totals
  const max = Math.max(1, ...(f.data?.days ?? []).map(d => d.runs))
  return (
    <>
      <Column title="Analytics" width="w-[260px]">
        <GroupLabel>Range</GroupLabel>
        {RANGES.map(([id, label]) => <ListItem key={id} title={label} selected={days === id} onClick={() => setDays(id)} />)}
        <p className="mt-3 border-t px-4 pt-3 text-xs text-muted-foreground">Counts finished jobs by their local finish day. A job that never finished is not counted.</p>
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Analytics" title={`Last ${days} days`} />
        <div className="flex-1 overflow-auto">
          <Section f={f}>{() => !f.data || f.data.totals.runs === 0 ? <Empty title="Nothing finished in this range.">Run an agent or accept a proposal, and the counts appear here.</Empty> : <>
            <div className="grid grid-cols-2 gap-3 border-b p-5 sm:grid-cols-4">
              {[['Runs', String(t!.runs)], ['Succeeded', String(t!.succeeded)], ['Failed', String(t!.failed)], ['Cancelled', String(t!.cancelled)], ['API price', money(t!.cost)], ['Issues opened', String(t!.issues_opened)], ['Issues now done', String(t!.issues_done)]].map(([q, v]) => (
                <div key={q} className="rounded-xl border bg-card px-4 py-3"><div className="text-xs text-muted-foreground">{q}</div><div className="mt-1 text-2xl font-semibold tabular-nums">{v}</div></div>
              ))}
            </div>
            <div className="p-5">
              <h2 className="mb-3 text-sm font-semibold">Runs per day</h2>
              <div className="flex h-40 items-end gap-1 overflow-x-auto" role="img" aria-label="Runs per day, succeeded and failed">
                {f.data.days.map(d => (
                  <div key={d.date} className="flex min-w-[14px] flex-1 flex-col items-center gap-1" title={`${d.date}: ${d.succeeded} ok, ${d.failed} failed, ${d.cancelled} cancelled`}>
                    <div className="flex w-full flex-col justify-end" style={{ height: `${Math.round((d.runs / max) * 120)}px` }}>
                      {d.failed > 0 && <div className="w-full bg-bad" style={{ height: `${(d.failed / max) * 120}px` }} />}
                      {d.cancelled > 0 && <div className="w-full bg-muted" style={{ height: `${(d.cancelled / max) * 120}px` }} />}
                      {d.succeeded > 0 && <div className="w-full bg-ok" style={{ height: `${(d.succeeded / max) * 120}px` }} />}
                    </div>
                    <span className="text-[9px] text-faint">{d.date.slice(5)}</span>
                  </div>
                ))}
              </div>
              <p className="mt-2 text-xs text-muted-foreground">Green succeeded, red failed, grey cancelled. “API price” is what an API would charge; your subscription covers it.</p>
            </div>
            <div className="grid gap-6 border-t p-5 lg:grid-cols-2">
              <div><h2 className="mb-2 text-sm font-semibold">By job kind</h2><table className="w-full text-sm"><tbody>{f.data.kinds.map(k => <tr key={k.kind} className="border-b last:border-0"><td className="py-1.5">{k.kind}</td><td className="text-right tabular-nums">{k.runs}</td><td className="w-20 text-right tabular-nums text-muted-foreground">{money(k.cost)}</td></tr>)}</tbody></table></div>
              <div><h2 className="mb-2 text-sm font-semibold">By agent</h2>{f.data.agents.length === 0 ? <p className="text-sm text-muted-foreground">No agent runs in this range.</p> : <table className="w-full text-sm"><tbody>{f.data.agents.map(a => <tr key={a.agent_id} className="border-b last:border-0"><td className="py-1.5">{a.name}</td><td className="text-right tabular-nums">{a.runs} ({a.succeeded} ok, {a.failed} failed)</td><td className="w-20 text-right tabular-nums text-muted-foreground">{money(a.cost)}</td></tr>)}</tbody></table>}</div>
            </div>
            <p className="px-5 pb-5 text-xs text-muted-foreground">“Issues now done” means done today and last updated in the range; there is no status history.</p>
          </>}</Section>
        </div>
      </section>
    </>
  )
}
