import { useState } from 'react'
import { Plus } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { api, ago, type Opportunity } from '../api'
import type { PageProps } from '../App'
import { step, useListKeys } from '../keys'
import { GroupLabel, Header } from '../shell'
import { Act, Dot, Empty, Section, useFetch, useOnline } from '../ui'

const GROUPS: [string, Opportunity['status'][]][] = [['Testing now', ['validating']], ['New', ['new']], ['Decided', ['validated', 'dropped']]]
const LABEL: Record<string, [string, 'needs' | 'run' | 'ok' | 'faint']> = { validating: ['Testing', 'needs'], new: ['New', 'run'], validated: ['Worth it', 'ok'], dropped: ['Dropped', 'faint'] }

export default function Opportunities({ tick }: PageProps) {
  const opps = useFetch<Opportunity[]>('/opportunities', tick)
  const [sel, setSel] = useState<number | null>(null)
  const [adding, setAdding] = useState(false)
  const list = opps.data ?? []
  const ordered = GROUPS.flatMap(([, st]) => list.filter(o => st.includes(o.status)))
  useListKeys(d => setSel(s => Number(step(ordered.map(o => String(o.id)), s === null ? null : String(s), d)) || null), () => { setSel(null); setAdding(false) })
  const selected = list.find(o => o.id === sel) ?? null
  return (
    <>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header title="Opportunities"><Button variant="outline" size="sm" onClick={() => { setAdding(true); setSel(null) }}><Plus className="size-4" />Add opportunity</Button></Header>
        <div className="flex-1 overflow-auto">
          <div className="mx-auto max-w-4xl px-3 pb-8">
            <Section f={opps}>{() => list.length === 0
              ? <Empty title="No opportunities yet.">Track a result with “Track as opportunity”, or add one yourself. Open ones feed the weekly review.</Empty>
              : GROUPS.map(([name, st]) => {
                const items = list.filter(o => st.includes(o.status))
                return items.length > 0 && <div key={name}><GroupLabel count={items.length}>{name}</GroupLabel>
                  {items.map(o => (
                    <button key={o.id} aria-selected={sel === o.id} onClick={() => { setSel(o.id); setAdding(false) }}
                      className="mx-1 grid w-[calc(100%-0.5rem)] grid-cols-[110px_1fr_150px_44px] items-center gap-3 rounded-xl px-3 py-3 text-left hover:bg-accent aria-selected:bg-accent">
                      <span className="flex items-center gap-2 text-sm text-muted-foreground"><Dot tone={LABEL[o.status][1]} />{name === 'Decided' ? LABEL[o.status][0] : ''}</span>
                      <span className="min-w-0"><span className="block truncate font-medium">{o.title}</span><span className="block truncate text-sm text-muted-foreground">{o.notes || 'No notes yet'}</span></span>
                      <span className="text-sm text-muted-foreground">{o.job_id ? `From job #${o.job_id}` : 'Added by you'}</span>
                      <time className="text-xs text-faint">{ago(o.updated_at)}</time>
                    </button>))}</div>
              })}</Section>
          </div>
        </div>
      </section>
      {(selected || adding) && <aside className="w-[400px] shrink-0 border-l bg-card">{adding ? <AddOpp onDone={id => { setAdding(false); setSel(id) }} /> : <OppDetail key={selected!.id} o={selected!} />}</aside>}
    </>
  )
}

function OppDetail({ o }: { o: Opportunity }) {
  const online = useOnline()
  const [notes, setNotes] = useState(o.notes)
  const [saved, setSaved] = useState<string | null>(null)
  const save = (body: object) => api(`/opportunities/${o.id}`, 'PUT', body).then(() => setSaved('Saved.'))
  return (
    <div className="flex h-full flex-col">
      <div className="flex-1 overflow-auto p-5">
        <p className="text-sm text-muted-foreground">{o.job_id ? <a className="underline" href={`#/jobs/${o.job_id}`}>From job #{o.job_id}</a> : 'Added by you'}</p>
        <h2 className="mt-1 mb-4 text-xl font-semibold tracking-tight">{o.title}</h2>
        <div className="mb-4 inline-flex gap-1 rounded-lg bg-muted p-1" role="group" aria-label="Status">
          {(['new', 'validating', 'validated', 'dropped'] as const).map(s => <Button key={s} size="sm" variant={o.status === s ? 'default' : 'ghost'} aria-pressed={o.status === s} disabled={!online} onClick={() => void save({ status: s })}>{LABEL[s][0]}</Button>)}
        </div>
        <label className="mb-2 block text-sm text-muted-foreground" htmlFor="opp-notes">What you've learned so far</label>
        <Textarea id="opp-notes" rows={10} value={notes} onChange={e => { setNotes(e.target.value); setSaved(null) }} placeholder="Who you talked to, what they said, what to try next" />
      </div>
      <div className="flex flex-wrap items-center gap-3 border-t p-4">
        <Act variant="default" onRun={() => save({ notes })}>Save notes</Act>
        {o.issue_id ? <a className="text-sm underline" href={`#/work/${o.issue_id}`}>Open issue</a>
          : <Act onRun={() => api<{ id: number }>(`/opportunities/${o.id}/promote`, 'POST').then(r => { location.hash = `/work/${r.id}` })} title="Make it an issue for an agent or yourself">Make it an issue</Act>}
        {saved && <span className="text-sm text-muted-foreground" role="status">{saved}</span>}
      </div>
    </div>
  )
}

function AddOpp({ onDone }: { onDone: (id: number) => void }) {
  const [title, setTitle] = useState('')
  return (
    <div className="flex h-full flex-col">
      <div className="flex-1 p-5"><h2 className="mb-4 text-xl font-semibold tracking-tight">Add opportunity</h2><Input autoFocus value={title} onChange={e => setTitle(e.target.value)} placeholder="Media kits for small newsletters" aria-label="Opportunity" /></div>
      <div className="border-t p-4"><Act variant="default" onRun={() => api<{ id: number }>('/opportunities', 'POST', { title }).then(r => onDone(r.id))}>Add</Act></div>
    </div>
  )
}
