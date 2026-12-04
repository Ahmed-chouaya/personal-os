import { useEffect } from 'react'
import type { ActionId, ItemAction } from './shortcuts'

type ItemHandlers = Partial<Record<ItemAction, () => void>>
type PageHandlers = Partial<Record<ActionId, () => void>>

/** The item A/E/R/U/N act on. Pinned to an item id, never to a list position (spec §3 safety rules). */
export const itemKeys: { current: { id: string; map: ItemHandlers } | null } = { current: null }

export function useItemKeys(id: string | null, map: ItemHandlers) {
  useEffect(() => {
    if (!id) return
    itemKeys.current = { id, map }
    return () => { if (itemKeys.current?.id === id) itemKeys.current = null }
  })
}

/** Page-scoped actions (the Work board) register here; the dispatcher calls only a mounted page. */
export const pageActions: { current: PageHandlers } = { current: {} }

export function usePageAction(id: ActionId, fn: () => void) {
  useEffect(() => {
    pageActions.current[id] = fn
    return () => { delete pageActions.current[id] }
  })
}

/** Pages listen for list movement and Esc from the global key handler. */
export function useListKeys(onMove: (delta: number) => void, onEscape?: () => void) {
  useEffect(() => {
    const m = (e: Event) => onMove((e as CustomEvent<number>).detail)
    const x = () => onEscape?.()
    addEventListener('pos:move', m); addEventListener('pos:escape', x)
    return () => { removeEventListener('pos:move', m); removeEventListener('pos:escape', x) }
  })
}

/** Move a selection by id through an ordered list of ids. */
export function step(ids: string[], current: string | null, delta: number): string | null {
  if (!ids.length) return null
  const i = current ? ids.indexOf(current) : -1
  if (i < 0) return ids[0]
  return ids[Math.max(0, Math.min(ids.length - 1, i + delta))]
}
