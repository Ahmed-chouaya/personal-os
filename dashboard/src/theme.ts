import { useSyncExternalStore } from 'react'

// v5 themes: System / Light / Dark / an imported slug. Applied by a class and, for an imported
// theme, one same-origin stylesheet link. The stored value is never interpolated raw.
const KEY = 'pos.theme'
const SHIPPED = ['system', 'light', 'dark']
const slug = /^[a-z0-9][a-z0-9-]{1,31}$/
let choice = read()
const listeners = new Set<() => void>()
const media = typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : null
const emit = () => { for (const l of listeners) l() }

function read(): string {
  try {
    const v = localStorage.getItem(KEY) ?? 'system'
    return v === 'system' || v === 'light' || v === 'dark' || slug.test(v) ? v : 'system'
  } catch { return 'system' }
}

export function applyTheme() {
  const root = document.documentElement
  const dark = choice === 'dark' || (choice === 'system' && !!media?.matches)
  root.classList.toggle('dark', dark)
  document.getElementById('pos-theme')?.remove()
  if (!SHIPPED.includes(choice)) {
    const link = document.createElement('link')
    link.id = 'pos-theme'
    link.rel = 'stylesheet'
    link.href = `/themes/${encodeURIComponent(choice)}.css`
    document.head.appendChild(link)
  }
}

export function initTheme() {
  applyTheme()
  media?.addEventListener('change', applyTheme)
}

export const getTheme = () => choice
export function setTheme(v: string) {
  choice = v === 'system' || v === 'light' || v === 'dark' || slug.test(v) ? v : 'system'
  try { localStorage.setItem(KEY, choice) } catch { /* private window */ }
  applyTheme()
  emit()
}
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l) } }
export const useTheme = () => useSyncExternalStore(subscribe, getTheme, getTheme)
