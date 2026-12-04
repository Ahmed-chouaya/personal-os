import { useEffect, useState } from 'react'
import { Pencil, Save, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Textarea } from '@/components/ui/textarea'
import { api, ago } from '../api'
import type { PageProps } from '../App'
import { Column, GroupLabel, Header, ListItem } from '../shell'
import { SafeResponse, Section, friendlyError, useFetch } from '../ui'

interface DocMeta { name: string; title: string; editable: boolean; updated_at: number | null; size: number }
interface DocBody { name: string; title: string; editable: boolean; text: string }

/** v5 Docs: the manual (read-only), goals and memory. The body is fetched once per name, never on
 *  the live tick, so a streaming run cannot overwrite what is being typed. */
export default function Docs({ param }: PageProps) {
  const list = useFetch<DocMeta[]>('/docs', 0)
  const names = ['manual', 'goals', 'memory']
  const [sel, setSel] = useState(param && names.includes(param) ? param : 'manual')
  const [body, setBody] = useState<DocBody | null>(null)
  const [draft, setDraft] = useState('')
  const [editing, setEditing] = useState(false)
  const [msg, setMsg] = useState('')

  useEffect(() => {
    let live = true
    api<DocBody>(`/docs/${sel}`).then(
      d => { if (!live) return; setBody(d); setDraft(d.text); setEditing(false); setMsg('') },
      e => live && setMsg(friendlyError(e)),
    )
    return () => { live = false }
  }, [sel])

  const dirty = editing && body !== null && draft !== body.text
  const choose = (name: string) => {
    if (dirty && !confirm('Discard your unsaved changes?')) return
    setSel(name)
  }
  const save = () => {
    if (!body?.editable) return
    api(`/files/${sel}`, 'PUT', { text: draft }).then(
      () => { setBody(b => (b ? { ...b, text: draft } : b)); setEditing(false); setMsg('Saved.'); list.reload?.() },
      e => setMsg(friendlyError(e)),
    )
  }

  return (
    <>
      <Column title="Docs" width="w-[260px]">
        <GroupLabel>Documents</GroupLabel>
        <Section f={list}>{() => (list.data ?? []).map(d => (
          <ListItem key={d.name} title={d.title} selected={sel === d.name} meta={d.size ? `${Math.max(1, Math.round(d.size / 1024))} KB` : undefined} sub={d.updated_at ? `updated ${ago(d.updated_at)}` : d.editable ? 'empty' : undefined} onClick={() => choose(d.name)} />
        ))}</Section>
        <p className="mt-3 border-t px-4 pt-3 text-xs text-muted-foreground">The manual ships with the app. Goals and memory are yours; the chat reads them.</p>
      </Column>
      <section className="flex min-w-0 flex-1 flex-col">
        <Header crumb="Docs" title={body?.title ?? 'Docs'}>
          {body?.editable && !editing && <Button variant="outline" size="sm" onClick={() => setEditing(true)}><Pencil className="size-4" />Edit</Button>}
          {editing && <><Button variant="outline" size="sm" onClick={() => { setDraft(body?.text ?? ''); setEditing(false); setMsg('') }}><X className="size-4" />Cancel</Button><Button size="sm" onClick={save} disabled={!dirty}><Save className="size-4" />Save</Button></>}
        </Header>
        <div className="flex-1 overflow-auto">
          {msg && <p role="status" className="border-b px-6 py-2 text-sm text-muted-foreground">{msg}</p>}
          {!body ? <p className="p-6 text-sm text-muted-foreground">Loading…</p>
            : editing ? <div className="mx-auto max-w-3xl p-6"><Textarea aria-label="Document text" rows={24} value={draft} onChange={e => setDraft(e.target.value)} /><p className="mt-2 text-xs text-muted-foreground">{dirty ? 'Unsaved changes.' : 'No changes yet.'} 200 KB max.</p></div>
            : <div className="mx-auto max-w-3xl p-6">{body.text.trim() ? <SafeResponse text={body.text} /> : <p className="text-sm text-muted-foreground">This document is empty. {body.editable && 'Use Edit to start it.'}</p>}</div>}
        </div>
      </section>
    </>
  )
}
