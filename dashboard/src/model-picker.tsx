import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react'
import { Popover } from 'radix-ui'
import { Asterisk, Check, ChevronDown, RefreshCw, Search, SquareTerminal, Star } from 'lucide-react'
import { cn } from '@/lib/utils'

/** One discovered model (daemon `GET /api/models`, spec v4.3). */
export interface Model { id: string; name: string; description: string; engine: 'claude' | 'opencode'; provider: string; efforts: string[]; recommended: boolean; tools: boolean }
export interface Catalog { models: Model[]; errors: Record<string, string> }

const LEVEL: Record<string, string> = { none: 'None', minimal: 'Minimal', low: 'Low', medium: 'Medium', high: 'High', xhigh: 'Extra high', max: 'Max' }
export const levelName = (e: string) => LEVEL[e] ?? e.charAt(0).toUpperCase() + e.slice(1)
const PROVIDER: Record<string, string> = { opencode: 'OpenCode', 'opencode-go': 'OpenCode Go', ollama: 'Ollama' }
const providerName = (p: string) => PROVIDER[p] ?? p
const EngineIcon = ({ engine, className }: { engine: string; className?: string }) =>
  engine === 'opencode' ? <SquareTerminal className={cn('size-4', className)} aria-hidden="true" /> : <Asterisk className={cn('size-4', className)} aria-hidden="true" />
const FAVS = 'pos.favModels'
const readFavs = (): string[] => { try { return JSON.parse(localStorage.getItem(FAVS) ?? '[]') } catch { return [] } }
const PREVIEW = 4 // rows per group before "Show more"

/** The model and reasoning picker: groups on the left, searchable models, the selected model's levels on the right. */
export function ModelPicker({ catalog, model, effort, onChange, onRefresh, refreshing, back }: {
  catalog: Catalog | null; model: string; effort: string; onChange: (model: string, effort: string) => void
  onRefresh: () => void; refreshing: boolean; back: () => void
}) {
  const [open, setOpen] = useState(false)
  const [q, setQ] = useState('')
  const [group, setGroup] = useState<'fav' | 'claude' | 'opencode'>('claude')
  const [more, setMore] = useState<Record<string, boolean>>({})
  const [favs, setFavs] = useState<string[]>(readFavs)
  const [hi, setHi] = useState(0)
  const search = useRef<HTMLInputElement>(null)
  const models = catalog?.models ?? []
  const cur = models.find(m => m.id === model)
  const curName = cur?.name ?? model
  useEffect(() => { if (open) { setQ(''); setHi(0); setGroup(cur?.engine ?? 'claude') } }, [open]) // eslint-disable-line react-hooks/exhaustive-deps
  const toggleFav = (id: string) => setFavs(f => { const n = f.includes(id) ? f.filter(x => x !== id) : [...f, id]; try { localStorage.setItem(FAVS, JSON.stringify(n)) } catch { /* private window */ } return n })

  // Sections in display order; each lists its models, cut to PREVIEW unless expanded or searching.
  const sections = useMemo(() => {
    const term = q.trim().toLowerCase()
    const match = (m: Model) => !term || `${m.name} ${m.id} ${providerName(m.provider)}`.toLowerCase().includes(term)
    const pick = (key: string, title: string, list: Model[]) => {
      const all = list.filter(match)
      return { key, title, all, shown: term || more[key] ? all : all.slice(0, PREVIEW) }
    }
    if (term) {
      const claude = pick('claude', 'Claude', models.filter(m => m.engine === 'claude'))
      const byProv = [...new Set(models.filter(m => m.engine === 'opencode').map(m => m.provider))].map(p => pick(p, providerName(p), models.filter(m => m.provider === p && m.engine === 'opencode')))
      return [claude, ...byProv].filter(s => s.all.length)
    }
    if (group === 'fav') return [pick('fav', 'Favorites', favs.map(id => models.find(m => m.id === id)).filter((m): m is Model => !!m))]
    if (group === 'claude') return [pick('claude', 'Claude', models.filter(m => m.engine === 'claude'))]
    return [...new Set(models.filter(m => m.engine === 'opencode').map(m => m.provider))].map(p => pick(p, providerName(p), models.filter(m => m.provider === p && m.engine === 'opencode')))
  }, [models, q, group, more, favs])
  const rows = sections.flatMap(s => s.shown)

  const choose = (m: Model) => onChange(m.id, m.efforts.includes(effort) ? effort : '')
  const onKey = (e: KeyboardEvent) => {
    const n = Number(e.key)
    if ((e.ctrlKey || e.metaKey) && n >= 1 && n <= 4 && rows[n - 1]) { e.preventDefault(); choose(rows[n - 1]); return }
    if (e.key === 'ArrowDown') { e.preventDefault(); setHi(h => Math.min(rows.length - 1, h + 1)) }
    if (e.key === 'ArrowUp') { e.preventDefault(); setHi(h => Math.max(0, h - 1)) }
    if (e.key === 'Enter' && rows[hi]) { e.preventDefault(); choose(rows[hi]) }
  }
  const label = `${curName}${effort ? ` ${levelName(effort)}` : ''}`

  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <button type="button" aria-label={`Model and reasoning: ${label}`} className="flex h-8 items-center gap-1.5 rounded-lg px-2 text-[13px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground data-[state=open]:bg-accent data-[state=open]:text-foreground">
          <EngineIcon engine={cur?.engine ?? 'claude'} className="size-3.5" /><span className="max-w-56 truncate">{label}</span><ChevronDown className="size-3.5 opacity-60" />
        </button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content side="top" align="start" sideOffset={8} onOpenAutoFocus={e => { e.preventDefault(); search.current?.focus() }} onCloseAutoFocus={e => { e.preventDefault(); back() }}
          onKeyDown={onKey} className="z-50 grid w-[min(680px,calc(100vw-2rem))] grid-cols-[48px_1fr_200px] overflow-hidden rounded-2xl border bg-popover text-popover-foreground shadow-xl data-[state=open]:animate-in data-[state=open]:fade-in-0">
          <nav aria-label="Model groups" className="flex flex-col items-center gap-1 border-r py-2">
            {([['fav', 'Favorites', <Star key="s" className="size-4" />], ['claude', 'Claude', <EngineIcon key="c" engine="claude" />], ['opencode', 'OpenCode', <EngineIcon key="o" engine="opencode" />]] as const)
              .filter(([g]) => g !== 'opencode' || models.some(m => m.engine === 'opencode') || catalog?.errors.opencode)
              .map(([g, name, icon]) => (
                <button key={g} type="button" aria-label={name} title={name} aria-pressed={!q && group === g} onClick={() => { setGroup(g); setQ(''); setHi(0) }}
                  className={cn('relative grid size-9 place-items-center rounded-lg text-muted-foreground hover:bg-accent hover:text-foreground', !q && group === g && 'bg-accent text-foreground')}>
                  {icon}{!q && group === g && <span className="absolute top-2 -right-[5px] h-5 w-0.5 rounded-full bg-foreground" aria-hidden="true" />}
                </button>
              ))}
          </nav>
          <div className="flex min-h-0 flex-col">
            <label className="mx-2 mt-2 flex h-9 items-center gap-2 rounded-lg border px-2.5 text-muted-foreground focus-within:border-ring">
              <Search className="size-4" /><input ref={search} value={q} onChange={e => { setQ(e.target.value); setHi(0) }} placeholder="Search models…" aria-label="Search models" className="flex-1 bg-transparent text-sm text-foreground outline-none placeholder:text-faint" />
            </label>
            <div role="listbox" aria-label="Models" className="max-h-80 min-h-40 overflow-y-auto p-1.5">
              {!catalog && <p className="px-2 py-3 text-sm text-muted-foreground">Finding your models…</p>}
              {catalog && rows.length === 0 && <p className="px-2 py-3 text-sm text-muted-foreground">{group === 'fav' && !q ? 'Star a model to keep it here.' : 'No model matches.'}</p>}
              {sections.map(s => (
                <div key={s.key}>
                  {(sections.length > 1 || s.key !== group) && s.key !== 'claude' && s.key !== 'fav' && <p className="px-2 pt-2 pb-1 text-xs text-muted-foreground">{s.title}</p>}
                  {s.shown.map(m => {
                    const i = rows.indexOf(m), sel = m.id === model, fav = favs.includes(m.id)
                    return (
                      <div key={m.id} role="option" aria-selected={sel} onMouseEnter={() => setHi(i)} onClick={() => choose(m)} title={m.description || m.id}
                        className={cn('group flex h-9 cursor-pointer items-center gap-2.5 rounded-lg px-2 text-sm', i === hi && 'bg-accent')}>
                        <EngineIcon engine={m.engine} className="shrink-0 text-muted-foreground" />
                        <span className="min-w-0 flex-1 truncate">{m.name}{m.recommended && <span className="ml-2 text-xs text-muted-foreground">recommended</span>}</span>
                        {sel && <Check className="size-4 shrink-0" aria-hidden="true" />}
                        <button type="button" aria-label={fav ? `Remove ${m.name} from favorites` : `Add ${m.name} to favorites`} aria-pressed={fav} onClick={e => { e.stopPropagation(); toggleFav(m.id) }}
                          className={cn('grid size-6 place-items-center rounded-md text-muted-foreground hover:text-foreground', !fav && 'opacity-0 group-hover:opacity-100 focus-visible:opacity-100')}>
                          <Star className={cn('size-3.5', fav && 'fill-current')} />
                        </button>
                        {i < 4 && <kbd className="rounded border border-current/20 px-1.5 font-sans text-[11px] text-muted-foreground tabular-nums">Ctrl+{i + 1}</kbd>}
                      </div>
                    )
                  })}
                  {!q && s.all.length > s.shown.length && <button type="button" onClick={() => setMore(x => ({ ...x, [s.key]: true }))} className="w-full rounded-lg px-2 py-1.5 text-left text-sm text-muted-foreground hover:bg-accent hover:text-foreground">Show {s.all.length - s.shown.length} more</button>}
                </div>
              ))}
            </div>
            <div className="flex items-center gap-2 border-t px-3 py-2 text-xs text-muted-foreground">
              <span className="min-w-0 flex-1 truncate" title={Object.entries(catalog?.errors ?? {}).map(([k, v]) => `${k}: ${v}`).join('\n')}>
                {catalog ? Object.keys(catalog.errors).length ? `Not available: ${Object.keys(catalog.errors).map(k => (k === 'opencode' ? 'OpenCode' : 'Claude')).join(', ')} (hover for why)` : `${models.length} models found on this PC` : ''}
              </span>
              <button type="button" onClick={onRefresh} disabled={refreshing} className="flex items-center gap-1 rounded-md px-1.5 py-1 hover:bg-accent hover:text-foreground disabled:opacity-50"><RefreshCw className={cn('size-3.5', refreshing && 'animate-spin')} />Refresh</button>
            </div>
          </div>
          <div className="flex flex-col border-l">
            <p className="flex items-center justify-between px-3 pt-3 pb-2 text-sm text-muted-foreground"><span>Reasoning</span><span className="truncate pl-2 text-xs">{curName}</span></p>
            <div className="mx-3 mb-1 border-t" />
            {cur?.efforts.length ? cur.efforts.map(e => (
              <button key={e} type="button" onClick={() => { onChange(model, effort === e ? '' : e); setOpen(false) }} aria-pressed={effort === e}
                className="mx-1.5 flex h-9 items-center justify-between rounded-lg px-2 text-left text-sm hover:bg-accent">
                {levelName(e)}{effort === e && <Check className="size-4" aria-hidden="true" />}
              </button>
            )) : <p className="px-3 py-2 text-sm text-muted-foreground">{cur ? 'This model has no reasoning levels.' : 'Pick a model first.'}</p>}
            {cur && cur.efforts.length > 0 && <p className="mt-auto px-3 pb-3 text-xs text-faint">{effort ? 'Pick it again for the default.' : 'Default: the model decides.'}</p>}
          </div>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  )
}
