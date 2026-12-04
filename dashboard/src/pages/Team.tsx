import { useEffect, useState } from 'react'
import { Plus, Trash2 } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Textarea } from '@/components/ui/textarea'
import { Badge } from '@/components/ui/badge'
import { Switch } from '@/components/ui/switch'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { api, type Agent, type Job, type Member, type Squad } from '../api'
import type { PageProps } from '../App'
import { Column, GroupLabel, Header, ListItem } from '../shell'
import { Dot, Empty, Section, friendlyError, useFetch } from '../ui'
import { toast } from 'sonner'

interface Skill { slug: string; enabled: boolean; licence: string; note: string }

export default function Team({ tick, nav, param }: PageProps) {
  const agents = useFetch<Agent[]>('/agents', tick)
  const skills = useFetch<Skill[]>('/skills', tick)
  const jobs = useFetch<Job[]>('/jobs?limit=200', tick)
  const squads = useFetch<Squad[]>('/squads', tick)
  const members = useFetch<Member[]>('/members', tick)
  const fromUrl = param && /^\d+$/.test(param) ? Number(param) : null
  const [sel, setSel] = useState<number | null>(fromUrl)
  const [creating, setCreating] = useState(false)
  const [tab, setTab] = useState<'agents' | 'members'>('agents')
  const [memberSel, setMemberSel] = useState<number | null>(null)
  const [squadName, setSquadName] = useState('')
  const [msg, setMsg] = useState('')
  useEffect(() => { if (fromUrl !== null) { setSel(fromUrl); setCreating(false) } }, [fromUrl])
  const list = agents.data ?? []
  const running = (id: number) => (jobs.data ?? []).some(j => j.agent_id === id && (j.state === 'queued' || j.state === 'running'))
  const group = (a: Agent) => (a.builtin === 1 ? 'Built-in' : (squads.data ?? []).find(s => s.id === a.squad_id)?.name ?? 'Ungrouped')
  const grouped = [...(agents.data ?? [])].sort((a, b) => (group(a) === 'Built-in' ? -1 : group(b) === 'Built-in' ? 1 : group(a).localeCompare(group(b)) || a.name.localeCompare(b.name)))
  const addSquad = () => api<{ id: number }>('/squads', 'POST', { name: squadName }).then(() => { setSquadName(''); squads.reload?.() }, e => setMsg(friendlyError(e)))
  const renameSquad = (sq: Squad) => { const n = prompt('Squad name', sq.name); if (n?.trim()) api(`/squads/${sq.id}`, 'PUT', { name: n.trim() }).then(() => squads.reload?.(), e => setMsg(friendlyError(e))) }
  const delSquad = (sq: Squad) => { if (confirm(`Delete the squad ${sq.name}? Its agents stay, without a squad.`)) api(`/squads/${sq.id}/delete`, 'POST').then(() => { squads.reload?.(); agents.reload?.() }, e => setMsg(friendlyError(e))) }
  return (
    <>
      <Column title="Team" width="w-[280px]" actions={<Button variant="outline" size="icon" className="size-8" aria-label={tab === 'agents' ? 'New agent' : 'New member'} onClick={() => { if (tab === 'agents') { setCreating(true); setSel(null) } else setMemberSel(-1) }}><Plus className="size-4" /></Button>}>
        <div className="px-3 pb-2"><div className="inline-flex rounded-lg bg-muted p-1" role="group" aria-label="Team view">
          {(['agents', 'members'] as const).map(t => <button key={t} onClick={() => { setTab(t); setSel(null); setCreating(false); setMemberSel(null) }} aria-pressed={tab === t} className={`rounded-md px-3 py-1 text-sm ${tab === t ? 'bg-background font-medium shadow-sm' : 'text-muted-foreground'}`}>{t === 'agents' ? 'Agents' : 'Members'}</button>)}
        </div></div>
        {tab === 'agents' ? <>
          {grouped.map((a, i) => {
            const g = group(a)
            const prev = i > 0 ? group(grouped[i - 1]) : null
            return <div key={a.id}>{g !== prev && <GroupLabel>{g}</GroupLabel>}
              <ListItem title={`${a.emoji} ${a.name}`.trim()} sub={`${a.profile === 'workspace' ? 'Workspace agent' : a.profile === 'web' ? 'Web agent' : 'No tools'}${a.available === false ? ' · unavailable' : ''}`} selected={sel === a.id && !creating} onClick={() => { setSel(a.id); setCreating(false) }} />
            </div>
          })}
          {list.length === 0 && <p className="px-4 py-2 text-sm text-muted-foreground">None yet.</p>}
          <GroupLabel>Squads</GroupLabel>
          {(squads.data ?? []).map(sq => <div key={sq.id} className="group mx-2 flex items-center">
            <ListItem title={sq.name} meta={String(sq.agents)} onClick={() => {}} />
            <button className="mr-1 hidden text-xs text-faint hover:text-foreground group-hover:block" aria-label={`Rename ${sq.name}`} onClick={() => renameSquad(sq)}>rename</button>
            <button className="mr-2 hidden text-xs text-bad group-hover:block" aria-label={`Delete ${sq.name}`} onClick={() => delSquad(sq)}>delete</button>
          </div>)}
          <div className="flex gap-1.5 px-4 py-2"><Input aria-label="New squad name" className="h-8" placeholder="New squad…" value={squadName} onChange={e => setSquadName(e.target.value)} /><Button size="sm" variant="outline" disabled={!squadName.trim()} onClick={addSquad}>Add</Button></div>
          {msg && <p className="px-4 text-xs text-bad" role="status">{msg}</p>}
        </> : <>
          {(members.data ?? []).map(m => <ListItem key={m.id} title={m.name} sub={m.role || undefined} selected={memberSel === m.id} onClick={() => setMemberSel(m.id)} />)}
          {(members.data ?? []).length === 0 && <p className="px-4 py-2 text-sm text-muted-foreground">No members yet.</p>}
          <p className="border-t px-4 pt-3 text-xs text-muted-foreground">A local roster. Personal OS has no accounts; a member grants nothing.</p>
        </>}
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Team" title={tab === 'members' ? (memberSel === -1 ? 'New member' : members.data?.find(m => m.id === memberSel)?.name ?? 'Members') : creating ? 'New agent' : sel !== null ? (list.find(a => a.id === sel)?.name ?? 'Agent') : 'Agents'}>
          <Button variant="outline" size="sm" onClick={() => { if (tab === 'agents') { setCreating(true); setSel(null) } else setMemberSel(-1) }}><Plus className="size-4" />{tab === 'agents' ? 'New agent' : 'New member'}</Button>
        </Header>
        <div className="flex-1 overflow-auto">
          {tab === 'members'
            ? memberSel !== null ? <MemberForm key={memberSel} member={memberSel === -1 ? null : members.data?.find(m => m.id === memberSel) ?? null} onDone={id => { setMemberSel(id); members.reload?.() }} onDeleted={() => { setMemberSel(null); members.reload?.() }} /> : <Section f={members}>{() => (members.data ?? []).length === 0 ? <Empty title="No members yet.">Add the people you work with; this is a local list, not a login.</Empty> : <ul className="divide-y">{(members.data ?? []).map(m => <li key={m.id}><button type="button" onClick={() => setMemberSel(m.id)} className="flex w-full items-start gap-3 px-5 py-3 text-left hover:bg-accent"><span className="min-w-0 flex-1"><span className="block font-medium">{m.name}</span><span className="block text-[13px] text-muted-foreground">{m.role || '—'}{m.email ? ` · ${m.email}` : ''}</span>{m.notes && <span className="mt-0.5 block truncate text-xs text-muted-foreground">{m.notes}</span>}</span></button></li>)}</ul>}</Section>
            : creating || sel !== null
              ? <AgentForm key={creating ? 'new' : sel} agent={creating ? null : list.find(a => a.id === sel) ?? null} skills={(skills.data ?? []).filter(s => s.enabled)} squads={squads.data ?? []} onSaved={id => { setCreating(false); setSel(id); nav(`team/${id}`) }} onDeleted={() => { setSel(null); nav('team') }} running={sel !== null && running(sel)} />
              : <Section f={agents}>{() => list.length === 0 ? <Empty title="No agents yet.">The Chief of staff and the Studio are built in.</Empty> : (
                <ul className="divide-y">
                  {grouped.map(a => (
                    <li key={a.id}>
                      <button type="button" onClick={() => { setSel(a.id); nav(`team/${a.id}`) }} className="flex w-full items-start gap-3 px-5 py-3 text-left hover:bg-accent">
                        <span className="mt-1.5"><Dot tone={a.available === false ? 'bad' : running(a.id) ? 'run' : 'ok'} /></span>
                        <span className="min-w-0 flex-1"><span className="block font-medium">{a.emoji} {a.name} <span className="font-mono text-xs text-muted-foreground">{a.slug}</span></span>
                          <span className="block text-[13px] text-muted-foreground">{a.profile === 'workspace' ? 'Workspace agent: shell, skills and files in a sandbox' : a.profile === 'web' ? 'Web agent: searches the web, changes nothing' : 'No tools: answers from what it is given'}{a.private_context === 1 ? ' · private context' : ''}</span></span>
                        <span className="flex items-center gap-2">{a.builtin === 1 && <Badge variant="secondary">built-in</Badge>}{group(a) !== 'Built-in' && group(a) !== 'Ungrouped' && <Badge variant="secondary">{group(a)}</Badge>}{a.available === false && <Badge variant="destructive">unavailable</Badge>}<span className="text-xs text-muted-foreground">{a.model ?? 'setting'}</span></span>
                      </button>
                    </li>
                  ))}
                </ul>)}
              </Section>}
        </div>
      </section>
    </>
  )
}

function AgentForm({ agent, skills, squads, onSaved, onDeleted, running }: { agent: Agent | null; skills: Skill[]; squads: Squad[]; onSaved: (id: number) => void; onDeleted: () => void; running: boolean }) {
  const [name, setName] = useState(agent?.name ?? '')
  const [slug, setSlug] = useState(agent?.slug ?? '')
  const [emoji, setEmoji] = useState(agent?.emoji ?? '')
  const [instructions, setInstructions] = useState(agent?.instructions ?? '')
  const [model, setModel] = useState(agent?.model ?? '')
  const [effort, setEffort] = useState(agent?.effort ?? '')
  const [profile, setProfile] = useState<'none' | 'web' | 'workspace'>((agent?.profile as 'none' | 'web' | 'workspace') ?? 'none')
  const [priv, setPriv] = useState(agent?.private_context === 1)
  const [squad, setSquad] = useState(agent?.squad_id ? String(agent.squad_id) : 'none')
  const [chosen, setChosen] = useState<string[]>(() => { try { return JSON.parse(agent?.skills ?? '[]') } catch { return [] } })
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  const builtin = agent?.builtin === 1
  const toggle = (s: string) => setChosen(c => (c.includes(s) ? c.filter(x => x !== s) : [...c, s]))
  const allSkills = chosen.includes('*')
  const save = () => {
    setBusy(true); setErr(null)
    const body: Record<string, unknown> = { name, slug, emoji, instructions, model: model.trim() || null, effort: effort.trim() || null, profile, private_context: priv, skills: allSkills ? ['*'] : chosen, squad_id: squad === 'none' ? null : Number(squad) }
    const done = (id: number) => { toast.success('Agent saved'); onSaved(id) }
    const fail = (e: { message?: string }) => setErr(friendlyError(String(e?.message ?? e)))
    ;(agent ? api(`/agents/${agent.id}`, 'PUT', body).then(() => done(agent.id)) : api<{ id: number }>('/agents', 'POST', body).then(r => done(r.id))).catch(fail).finally(() => setBusy(false))
  }
  const del = () => {
    if (!agent || !confirm(`Delete ${agent.name}? Its past runs stay in the timeline.`)) return
    api(`/agents/${agent.id}/delete`, 'POST').then(onDeleted).catch(e => setErr(friendlyError(String(e.message))))
  }
  return (
    <div className="mx-auto flex max-w-2xl flex-col gap-4 px-6 py-6">
      <div className="grid grid-cols-[1fr_1fr_80px] gap-2">
        <div className="flex flex-col gap-1"><label className="text-sm font-medium" htmlFor="ag-name">Name</label><Input id="ag-name" value={name} onChange={e => setName(e.target.value)} maxLength={120} /></div>
        <div className="flex flex-col gap-1"><label className="text-sm font-medium" htmlFor="ag-slug">Slug</label><Input id="ag-slug" value={slug} onChange={e => setSlug(e.target.value)} disabled={builtin} placeholder="studio-2" /></div>
        <div className="flex flex-col gap-1"><label className="text-sm font-medium" htmlFor="ag-emoji">Emoji</label><Input id="ag-emoji" value={emoji} onChange={e => setEmoji(e.target.value)} maxLength={4} /></div>
      </div>
      <div className="flex flex-col gap-1"><label className="text-sm font-medium" htmlFor="ag-ins">Instructions (the first thing every run reads)</label>
        <Textarea id="ag-ins" rows={5} value={instructions} onChange={e => setInstructions(e.target.value)} /></div>
      <div className="grid grid-cols-2 gap-2">
        <div className="flex flex-col gap-1"><label className="text-sm font-medium" htmlFor="ag-model">Model</label><Input id="ag-model" value={model} onChange={e => setModel(e.target.value)} placeholder="empty = the Settings model, or provider/model" /></div>
        <div className="flex flex-col gap-1"><label className="text-sm font-medium" htmlFor="ag-effort">Effort / variant</label><Input id="ag-effort" value={effort} onChange={e => setEffort(e.target.value)} placeholder="empty = default" /></div>
      </div>
      <div className="grid grid-cols-2 gap-2">
        <div className="flex flex-col gap-1"><label className="text-sm font-medium">Profile</label>
          <Select value={profile} onValueChange={v => { setProfile(v as 'none' | 'web' | 'workspace'); if (v !== 'workspace') setChosen([]) }}><SelectTrigger aria-label="Profile" disabled={builtin}><SelectValue /></SelectTrigger>
            <SelectContent><SelectItem value="none">No tools</SelectItem><SelectItem value="web">Web (search)</SelectItem><SelectItem value="workspace">Workspace: shell, skills and files in a sandbox</SelectItem></SelectContent></Select></div>
        <div className="flex items-center justify-between rounded-md border px-3"><label className="text-sm font-medium" htmlFor="ag-private">Private context</label><Switch id="ag-private" checked={priv} onCheckedChange={setPriv} disabled={builtin} /></div>
      </div>
      {squads.length > 0 && <div className="flex flex-col gap-1"><label className="text-sm font-medium" htmlFor="ag-squad">Squad</label>
        <select id="ag-squad" className="h-9 rounded-md border bg-background px-2 text-sm" value={squad} onChange={e => setSquad(e.target.value)}><option value="none">No squad</option>{squads.map(sq => <option key={sq.id} value={String(sq.id)}>{sq.name}</option>)}</select></div>}
      <p className="text-xs text-muted-foreground">Only the no-tools profile can hold private context; web and workspace agents never receive it. Only a workspace agent can load skills.</p>
      <fieldset className="flex flex-col gap-2"><legend className="text-sm font-medium">Skills</legend>
        <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={allSkills} onChange={() => setChosen(allSkills ? [] : ['*'])} />Every enabled skill</label>
        <div className="grid grid-cols-2 gap-1.5">
          {skills.map(s => <label key={s.slug} className="flex items-center gap-2 text-sm"><input type="checkbox" checked={allSkills || chosen.includes(s.slug)} disabled={allSkills} onChange={() => toggle(s.slug)} />{s.slug}</label>)}
        </div>
      </fieldset>
      {err && <p role="alert" className="text-sm text-bad">{err}</p>}
      <div className="flex items-center gap-2">
        <Button onClick={save} disabled={busy || running}>{agent ? 'Save' : 'Create agent'}</Button>
        {running && <span className="text-xs text-muted-foreground">a run is queued or active; wait for it to edit</span>}
        <span className="flex-1" />
        {agent && !builtin && <Button variant="ghost" size="sm" onClick={del}><Trash2 className="size-4" />Delete</Button>}
        {builtin && <span className="text-xs text-muted-foreground">built-in: the slug, profile and private flag are fixed</span>}
      </div>
    </div>
  )
}

/** A local roster row. Email is rendered as text everywhere, never as a mailto link. */
function MemberForm({ member, onDone, onDeleted }: { member: Member | null; onDone: (id: number) => void; onDeleted: () => void }) {
  const [name, setName] = useState(member?.name ?? '')
  const [role, setRole] = useState(member?.role ?? '')
  const [email, setEmail] = useState(member?.email ?? '')
  const [notes, setNotes] = useState(member?.notes ?? '')
  const [err, setErr] = useState('')
  const save = () => {
    const body = { name, role, email, notes }
    ;(member
      ? api(`/members/${member.id}`, 'PUT', body).then(() => onDone(member.id))
      : api<{ id: number }>('/members', 'POST', body).then(r => onDone(r.id))
    ).catch(e => setErr(friendlyError(String(e.message))))
  }
  const del = () => { if (member && confirm(`Remove ${member.name} from the roster?`)) api(`/members/${member.id}/delete`, 'POST').then(onDeleted, e => setErr(friendlyError(String(e.message)))) }
  return (
    <div className="mx-auto flex max-w-xl flex-col gap-3 px-6 py-6">
      <label className="text-sm font-medium" htmlFor="m-name">Name<Input id="m-name" className="mt-1" value={name} onChange={e => setName(e.target.value)} /></label>
      <label className="text-sm font-medium" htmlFor="m-role">Role<Input id="m-role" className="mt-1" value={role} onChange={e => setRole(e.target.value)} /></label>
      <label className="text-sm font-medium" htmlFor="m-email">Email<Input id="m-email" className="mt-1" value={email} onChange={e => setEmail(e.target.value)} placeholder="optional" /><span className="text-xs text-muted-foreground">Shown as text; never opened as a link.</span></label>
      <label className="text-sm font-medium" htmlFor="m-notes">Notes<Textarea id="m-notes" className="mt-1" rows={4} value={notes} onChange={e => setNotes(e.target.value)} /></label>
      {err && <p role="alert" className="text-sm text-bad">{err}</p>}
      <div className="flex items-center gap-2"><Button onClick={save} disabled={!name.trim()}>{member ? 'Save' : 'Add member'}</Button>{member && <Button variant="ghost" size="sm" onClick={del}><Trash2 className="size-4" />Remove</Button>}</div>
    </div>
  )
}
