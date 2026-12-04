import { createContext, useContext, useEffect, useState, type ReactNode } from 'react'
import { Streamdown } from 'streamdown'
import { code } from '@streamdown/code'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { cn } from '@/lib/utils'
import { api, PRIVATE_KINDS } from './api'

/**
 * Agent output is untrusted: no raw HTML, no images, no diagram or maths rendering,
 * and links in private-context results stay plain text (spec v3 §7b).
 */
export function SafeResponse({ text, kind, className }: { text: string; kind?: string; className?: string }) {
  const priv = kind !== undefined && PRIVATE_KINDS.includes(kind)
  return (
    <Streamdown
      className={cn('max-w-none text-[15px] leading-7 [&>*:first-child]:mt-0 [&>*:last-child]:mb-0 [&_ul]:list-disc [&_ul]:pl-5 [&_ol]:list-decimal [&_ol]:pl-5', className)}
      skipHtml
      disallowedElements={['img']}
      plugins={{ code }}
      components={priv ? { a: ({ children, href }) => <span>{children} <span className="text-muted-foreground text-sm break-all">{href}</span></span> } : undefined}
    >
      {text}
    </Streamdown>
  )
}

/** Live connection to the daemon: `online` gates every mutation. */
export const Online = createContext(true)
export const useOnline = () => useContext(Online)

export interface Fetched<T> { data: T | null; error: string | null; loading: boolean; asOf: number | null; reload: () => void }

export function useFetch<T>(path: string | null, tick: number): Fetched<T> {
  const [state, set] = useState<{ data: T | null; error: string | null; loading: boolean; asOf: number | null }>({ data: null, error: null, loading: true, asOf: null })
  const [nonce, setNonce] = useState(0)
  useEffect(() => {
    if (!path) return
    let live = true
    api<T>(path).then(
      d => live && set({ data: d, error: null, loading: false, asOf: Date.now() }),
      e => live && set(s => ({ ...s, error: String(e.message ?? e), loading: false })),
    )
    return () => { live = false }
  }, [path, tick, nonce])
  return { ...state, reload: () => setNonce(n => n + 1) }
}

export function Section<T>({ f, children, skeleton = 3 }: { f: Fetched<T>; children: (d: T) => ReactNode; skeleton?: number }) {
  if (f.data === null && f.loading) return <div className="grid gap-2 p-4">{Array.from({ length: skeleton }, (_, i) => <Skeleton key={i} className="h-12 w-full" />)}</div>
  if (f.data === null) return <p className="p-4 text-sm text-bad">Couldn't load this: {f.error}. <button className="underline" onClick={f.reload}>Try again</button></p>
  return <>{f.error && <p className="px-4 py-2 text-sm text-bad">Showing data from {new Date(f.asOf ?? 0).toLocaleTimeString()}: {f.error}</p>}{children(f.data)}</>
}

/** A button that is disabled while the daemon is unreachable and reports its own error. */
export function Act({ onRun, children, variant = 'outline', k, title, size = 'sm', disabled = false }: { onRun: () => Promise<unknown>; children: ReactNode; variant?: 'default' | 'outline' | 'ghost' | 'destructive' | 'secondary'; k?: string; title?: string; size?: 'sm' | 'default'; disabled?: boolean }) {
  const online = useOnline()
  const [busy, setBusy] = useState(false)
  const [err, setErr] = useState<string | null>(null)
  return (
    <span className="inline-flex flex-col gap-1">
      <Button variant={variant} size={size} disabled={!online || busy || disabled} title={title ?? (online ? undefined : 'The daemon is unreachable')}
        onClick={() => { setBusy(true); setErr(null); onRun().catch(e => setErr(String(e.message ?? e))).finally(() => setBusy(false)) }}>
        {children}{k && <Kbd k={k} />}
      </Button>
      {err && <span className="text-xs text-bad" role="alert">{friendlyError(err)}</span>}
    </span>
  )
}

export const Kbd = ({ k, className }: { k: string; className?: string }) => (
  <kbd className={cn('ml-1 rounded border border-current/20 px-1.5 font-mono text-[11px] leading-4 opacity-70', className)}>{k}</kbd>
)

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return <div className="px-6 py-10 text-muted-foreground"><p className="mb-1 text-base font-medium text-foreground">{title}</p>{children}</div>
}

/** A row of mutually exclusive buttons (a filter or a view switch). Tabs without panels are not tabs. */
export function Segmented<T extends string>({ value, onChange, options, label, className }: { value: T; onChange: (v: T) => void; options: [T, ReactNode][]; label: string; className?: string }) {
  return (
    <div role="group" aria-label={label} className={cn('flex rounded-lg bg-muted p-[3px]', className)}>
      {options.map(([v, l]) => (
        <button key={v} type="button" aria-pressed={value === v} onClick={() => onChange(v)}
          className="flex-1 rounded-md px-2.5 py-1 text-sm whitespace-nowrap text-muted-foreground tabular-nums transition-colors hover:text-foreground aria-pressed:bg-background aria-pressed:text-foreground aria-pressed:shadow-sm focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none">{l}</button>
      ))}
    </div>
  )
}

/** Daemon and agent errors in plain words, keeping the raw code for reference. */
const ERRORS: [RegExp, string][] = [
  [/Failed to authenticate|auth login|not logged in/i, 'Claude Code is signed out. Run claude auth login in a terminal, then try again.'],
  [/error_max_turns/, 'Claude hit its step limit before finishing. Run it again, or narrow the question.'],
  [/no result/, 'Claude stopped without an answer. Run it again.'],
  [/cancelled by user/, 'You cancelled it.'],
  // Claude only: OpenCode has its own limits and its daemon message says which model, why and when it resets.
  [/claude.*(rate.?limit|usage limit)|(rate.?limit|usage limit).*claude/i, 'Your Claude usage limit was reached. It runs again after the reset.'],
  [/interrupted/, 'The daemon restarted while this was running. Run it again.'],
  [/timed? ?out/i, 'It took too long and was stopped. Run it again, or narrow the question.'],
]
/** A short, plain message for any thrown value. Never returns an object (React cannot render one). */
export const friendlyError = (e: unknown) => {
  const s = e instanceof Error ? e.message : e == null ? '' : String(e)
  return s ? (ERRORS.find(([r]) => r.test(s))?.[1] ?? s) : ''
}

/** The state dot used everywhere: colour carries meaning only. */
export function Dot({ tone }: { tone: 'needs' | 'ok' | 'bad' | 'run' | 'faint' }) {
  const c = { needs: 'bg-needs', ok: 'bg-ok', bad: 'bg-bad', run: 'bg-run', faint: 'bg-faint' }[tone]
  return <span className={cn('inline-block size-2 shrink-0 rounded-full', c)} aria-hidden="true" />
}
