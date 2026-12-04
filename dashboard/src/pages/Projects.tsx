import { useState } from 'react'
import { Plus, RefreshCw, Play } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { api, ago, type Project } from '../api'
import type { PageProps } from '../App'
import { Column, GroupLabel, Header, ListItem } from '../shell'
import { Empty, Section, friendlyError, useFetch } from '../ui'
import { toast } from 'sonner'

/** v5 projects: a mirrored repo the daemon hands to a run as a sanitized checkout. */
export default function Projects({ tick, nav }: PageProps) {
  const projects = useFetch<Project[]>('/projects', tick)
  const [sel, setSel] = useState<number | null>(null)
  const [adding, setAdding] = useState(false)
  const list = projects.data ?? []
  const selected = list.find(p => p.id === sel) ?? null
  return (
    <>
      <Column title="Projects" width="w-[300px]" actions={<Button variant="outline" size="icon" className="size-8" aria-label="Add a project" onClick={() => { setAdding(true); setSel(null) }}><Plus className="size-4" /></Button>}>
        <GroupLabel count={list.length}>Repositories</GroupLabel>
        <Section f={projects}>{() => list.length === 0
          ? <Empty title="No projects yet.">Add a repo under <code>~/Projects</code> (or a GitHub URL). A review runs on a copy, never your working tree.</Empty>
          : list.map(p => <ListItem key={p.id} selected={sel === p.id} title={p.name} sub={`${p.kind} · ${p.default_branch ?? 'default branch'}`} meta={p.open_issues ? `${p.open_issues} open` : undefined} onClick={() => { setSel(p.id); setAdding(false) }} />)}
        </Section>
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Projects" title={adding ? 'Add a project' : selected?.name ?? 'Projects'}>
          <Button variant="outline" size="sm" onClick={() => { setAdding(true); setSel(null) }}><Plus className="size-4" />Add</Button>
        </Header>
        <div className="flex-1 overflow-auto p-5">
          {adding ? <NewProject onDone={id => { setAdding(false); setSel(id); projects.reload?.() }} /> : selected ? <ProjectView key={selected.id} p={selected} nav={nav} reload={() => projects.reload?.()} /> : <p className="text-sm text-muted-foreground">Pick a project, or add one.</p>}
        </div>
      </section>
    </>
  )
}

function NewProject({ onDone }: { onDone: (id: number) => void }) {
  const [name, setName] = useState('')
  const [slug, setSlug] = useState('')
  const [source, setSource] = useState('')
  const [branch, setBranch] = useState('')
  const [err, setErr] = useState('')
  const [busy, setBusy] = useState(false)
  return (
    <form className="max-w-xl space-y-3" onSubmit={e => {
      e.preventDefault()
      setBusy(true); setErr('')
      api<{ id: number }>('/projects', 'POST', { name, slug, source, default_branch: branch.trim() || null })
        .then(r => { toast('Cloning the mirror…', { description: 'It appears in the list when the clone finishes.' }); onDone(r.id) })
        .catch(e => setErr(friendlyError(e)))
        .finally(() => setBusy(false))
    }}>
      <div className="text-sm font-medium"><label htmlFor="np-name">Name</label><Input id="np-name" className="mt-1" value={name} onChange={e => { setName(e.target.value); if (!slug) setSlug(e.target.value.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 32)) }} placeholder="Sponsypal" required /></div>
      <div className="text-sm font-medium"><label htmlFor="np-slug">Slug</label><Input id="np-slug" className="mt-1" value={slug} onChange={e => setSlug(e.target.value)} placeholder="sponsypal" required /><span className="text-xs font-normal text-muted-foreground">Lowercase letters, digits and dashes; 2 to 32.</span></div>
      <div className="text-sm font-medium"><label htmlFor="np-source">Source</label><Input id="np-source" className="mt-1" value={source} onChange={e => setSource(e.target.value)} placeholder="~/Projects/sponsypal or https://github.com/owner/repo" required /><span className="text-xs font-normal text-muted-foreground">A folder inside your projects folder, or a GitHub URL.</span></div>
      <div className="text-sm font-medium"><label htmlFor="np-branch">Branch <span className="font-normal text-muted-foreground">(optional)</span></label><Input id="np-branch" className="mt-1" value={branch} onChange={e => setBranch(e.target.value)} placeholder="main" /></div>
      {err && <p className="text-sm text-destructive" role="alert">{err}</p>}
      <Button type="submit" disabled={busy}>{busy ? 'Adding…' : 'Add project'}</Button>
    </form>
  )
}

function ProjectView({ p, nav, reload }: { p: Project; nav: (to: string) => void; reload: () => void }) {
  const [branch, setBranch] = useState(p.default_branch ?? '')
  const [err, setErr] = useState('')
  const act = (path: string, body?: object) => api(path, 'POST', body).then(() => reload()).catch(e => setErr(friendlyError(e)))
  return (
    <div className="max-w-2xl space-y-4">
      <dl className="grid grid-cols-[130px_1fr] gap-2 text-sm">
        <dt className="text-muted-foreground">Source</dt><dd className="break-all">{p.source}</dd>
        <dt className="text-muted-foreground">Kind</dt><dd>{p.kind === 'github' ? 'GitHub mirror' : 'Local mirror'}</dd>
        <dt className="text-muted-foreground">Last snapshot</dt><dd>{p.last_snapshot_at ? ago(p.last_snapshot_at) : 'never'}{p.last_sha && <span className="ml-2 font-mono text-xs text-muted-foreground">{p.last_sha.slice(0, 10)}</span>}</dd>
        <dt className="text-muted-foreground">Open issues</dt><dd>{p.open_issues}</dd>
      </dl>
      <div className="flex flex-wrap items-end gap-2">
        <label className="block text-sm font-medium">Branch<Input className="mt-1 w-56" value={branch} onChange={e => setBranch(e.target.value)} placeholder="default branch" /></label>
        <Button variant="outline" onClick={() => api(`/projects/${p.id}`, 'PUT', { default_branch: branch.trim() || null }).then(reload).catch(e => setErr(friendlyError(e)))}>Save branch</Button>
        <Button variant="outline" onClick={() => { act(`/projects/${p.id}/refresh`); toast('Refreshing the mirror…', { description: 'Runs in the background; the list updates when it finishes.' }) }}><RefreshCw className="size-4" />Refresh</Button>
        <Button onClick={() => act(`/projects/${p.id}/review`).then(() => toast('Review queued', { description: 'It runs on a copy of the branch, and the result lands as an issue.' }))}><Play className="size-4" />Review now</Button>
      </div>
      <div>
        <Button variant="ghost" className="text-destructive" onClick={() => { if (confirm(`Remove ${p.name}? Its mirror is deleted; finished issues keep the name.`)) act(`/projects/${p.id}/delete`).then(() => nav('projects')) }}>Remove project</Button>
      </div>
      {err && <p className="text-sm text-destructive" role="alert">{err}</p>}
      <p className="text-sm text-muted-foreground">A review runs in a disposable checkout: no remotes, no hooks, no credentials. The agent can only hand back a patch in <code>outputs/</code>; nothing is pushed.</p>
    </div>
  )
}
