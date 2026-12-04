import { useEffect, useRef, useState, type ClipboardEvent, type DragEvent, type KeyboardEvent } from 'react'
import { ArrowUp, FileText, Image as ImageIcon, Loader2, Paperclip, Square, X } from 'lucide-react'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { cn } from '@/lib/utils'
import { friendlyError } from './ui'
import { apiToken } from './api'
import { ModelPicker, type Catalog } from './model-picker'

export interface Attached { key: string; name: string; kind: string; size: number; preview?: string; id?: string; status: 'uploading' | 'ready' | 'error'; error?: string }
const ACCEPT = 'image/png,image/jpeg,image/gif,image/webp,video/mp4,video/webm,video/quicktime,application/pdf,.txt,.md,.csv,.json,.yaml,.yml,.toml,.xml,.html,.css,.js,.jsx,.ts,.tsx,.py,.rs,.go,.java,.rb,.php,.sh,.sql,.log'
export const MAX_FILES = 4
const kb = (n: number) => (n >= 1 << 20 ? `${(n / (1 << 20)).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`)

/** Uploads one file; the daemon decides its real type from the bytes and refuses anything else. */
async function upload(f: File): Promise<{ id: string; kind: string }> {
  const r = await fetch(`/api/uploads?name=${encodeURIComponent(f.name)}`, { method: 'POST', headers: { 'X-POS': apiToken() }, body: f })
  if (!r.ok) throw new Error((await r.text()) || `upload failed (${r.status})`)
  return r.json()
}

/** The chat composer: attachments (paperclip, drop, paste), model and effort pickers, send or stop. */
export function Composer({ onSend, onStop, busy, disabled, model, effort, onModel, catalog, onRefresh, refreshing, placeholder }: {
  onSend: (text: string, files: Attached[]) => void; onStop: () => void; busy: boolean; disabled: boolean
  model: string; effort: string; onModel: (model: string, effort: string) => void
  catalog: Catalog | null; onRefresh: () => void; refreshing: boolean; placeholder: string
}) {
  const [text, setText] = useState('')
  const [files, setFiles] = useState<Attached[]>([])
  const [drag, setDrag] = useState(false)
  const box = useRef<HTMLTextAreaElement>(null)
  const pick = useRef<HTMLInputElement>(null)
  useEffect(() => { box.current?.focus() }, [])
  // Grow with the text up to about 12 lines, then scroll.
  useEffect(() => { const t = box.current; if (t) { t.style.height = 'auto'; t.style.height = `${Math.min(t.scrollHeight, 288)}px` } }, [text])

  const add = (list: FileList | File[]) => {
    const room = MAX_FILES - files.length
    for (const f of [...list].slice(0, Math.max(0, room))) {
      const key = `${f.name}-${f.size}-${Math.random().toString(36).slice(2, 7)}`
      const kind = f.type.startsWith('image/') ? 'image' : f.type.startsWith('video/') ? 'video' : f.type === 'application/pdf' ? 'pdf' : 'text'
      setFiles(fs => [...fs, { key, name: f.name, kind, size: f.size, preview: kind === 'image' ? URL.createObjectURL(f) : undefined, status: 'uploading' }])
      upload(f).then(
        r => setFiles(fs => fs.map(x => (x.key === key ? { ...x, id: r.id, kind: r.kind, status: 'ready' } : x))),
        e => setFiles(fs => fs.map(x => (x.key === key ? { ...x, status: 'error', error: friendlyError(String(e.message)) } : x))),
      )
    }
  }
  const remove = (key: string) => setFiles(fs => { const f = fs.find(x => x.key === key); if (f?.preview) URL.revokeObjectURL(f.preview); return fs.filter(x => x.key !== key) })
  const ready = files.every(f => f.status === 'ready')
  const canSend = !disabled && !busy && ready && (text.trim().length > 0)
  const send = () => {
    if (!canSend) return
    onSend(text.trim(), files)
    setText(''); setFiles([])
  }
  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send() }
  }
  const onPaste = (e: ClipboardEvent) => { const fs = [...e.clipboardData.files]; if (fs.length) { e.preventDefault(); add(fs) } }
  const onDrop = (e: DragEvent) => { e.preventDefault(); setDrag(false); if (e.dataTransfer.files.length) add(e.dataTransfer.files) }
  const cur = catalog?.models.find(m => m.id === model)
  // Only Claude counts against the weekly limit the daemon tracks.
  const costly = (cur?.engine ?? 'claude') === 'claude' && (/opus/i.test(cur?.name ?? model) || effort === 'xhigh' || effort === 'max')

  return (
    <div onDragOver={e => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); setDrag(true) } }} onDragLeave={e => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setDrag(false) }} onDrop={onDrop}
      className={cn('relative rounded-2xl border bg-card shadow-sm transition-[border-color,box-shadow] focus-within:border-ring/60 focus-within:shadow-md', drag && 'border-needs')}>
      {drag && <div className="pointer-events-none absolute inset-0 z-10 grid place-items-center rounded-2xl bg-background/85 text-sm font-medium">Drop to attach (up to {MAX_FILES} files)</div>}
      {files.length > 0 && (
        <ul className="flex flex-wrap gap-2 px-3 pt-3" aria-label="Attached files">
          {files.map(f => (
            <li key={f.key} className={cn('group relative flex max-w-60 items-center gap-2 rounded-xl border bg-background py-1.5 pr-8 pl-1.5 text-sm', f.status === 'error' && 'border-bad/50')} title={f.error ?? f.name}>
              {f.preview ? <img src={f.preview} alt="" width={36} height={36} className="size-9 rounded-lg object-cover" />
                : <span className="grid size-9 place-items-center rounded-lg bg-muted">{f.kind === 'image' ? <ImageIcon className="size-4" /> : <FileText className="size-4" />}</span>}
              <span className="min-w-0"><span className="block truncate font-medium">{f.name}</span>
                <span className={cn('block truncate text-xs', f.status === 'error' ? 'text-bad' : 'text-muted-foreground')}>{f.status === 'uploading' ? 'Uploading…' : f.status === 'error' ? f.error : `${f.kind === 'pdf' ? 'PDF' : f.kind === 'image' ? 'Image' : f.kind === 'video' ? 'Video' : 'Text'}, ${kb(f.size)}`}</span></span>
              {f.status === 'uploading' && <Loader2 className="absolute top-1/2 right-2.5 size-4 -translate-y-1/2 animate-spin text-muted-foreground" aria-hidden="true" />}
              {f.status !== 'uploading' && <button type="button" onClick={() => remove(f.key)} aria-label={`Remove ${f.name}`} className="absolute top-1/2 right-1.5 grid size-6 -translate-y-1/2 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"><X className="size-3.5" /></button>}
            </li>
          ))}
        </ul>
      )}
      <textarea ref={box} rows={2} value={text} onChange={e => setText(e.target.value)} onKeyDown={onKey} onPaste={onPaste} disabled={disabled}
        placeholder={placeholder} aria-label="Message" name="message" autoComplete="off"
        className="block max-h-72 w-full resize-none bg-transparent px-4 pt-3.5 pb-1 text-[15px] leading-6 outline-none placeholder:text-faint disabled:opacity-60" />
      <div className="flex items-center gap-1 px-2 pt-1 pb-2">
        <input ref={pick} type="file" multiple accept={ACCEPT} className="hidden" onChange={e => { if (e.target.files) add(e.target.files); e.target.value = '' }} />
        <Tooltip><TooltipTrigger asChild>
          <button type="button" aria-label="Attach files" disabled={disabled || files.length >= MAX_FILES} onClick={() => pick.current?.click()}
            className="grid size-8 place-items-center rounded-lg text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:opacity-40"><Paperclip className="size-4" /></button>
        </TooltipTrigger><TooltipContent>Attach images, videos, PDFs or text files (up to {MAX_FILES})</TooltipContent></Tooltip>
        <span className="mx-1 h-4 w-px bg-border" aria-hidden="true" />
        <ModelPicker catalog={catalog} model={model} effort={effort} onChange={onModel} onRefresh={onRefresh} refreshing={refreshing} back={() => box.current?.focus()} />
        {costly && <span className="ml-1 hidden text-xs text-needs md:inline">Uses more of your weekly limit</span>}
        <span className="flex-1" />
        <span className="mr-2 hidden text-xs text-faint lg:inline">Enter to send, Shift+Enter for a new line</span>
        {busy
          ? <button type="button" onClick={onStop} aria-label="Stop" className="grid size-8 place-items-center rounded-full bg-foreground text-background transition-opacity hover:opacity-85"><Square className="size-3 fill-current" /></button>
          : <button type="button" onClick={send} disabled={!canSend} aria-label="Send" className="grid size-8 place-items-center rounded-full bg-foreground text-background transition-opacity hover:opacity-85 disabled:opacity-25"><ArrowUp className="size-4" /></button>}
      </div>
    </div>
  )
}

