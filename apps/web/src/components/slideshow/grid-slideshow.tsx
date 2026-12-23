import { type RefObject, useEffect, useRef } from 'react'

import { useHeaderSlots } from '@/components/header-slots'
import type { TileOpen } from '@/components/timeline/tile'
import { isShortcut, ownsKeys } from '@/lib/shortcuts'
import { SLIDESHOW_KEY } from '@/lib/slideshow'

import { useSlideshow } from './use-slideshow'

/**
 * The slideshow of a grid by its key: from the focused tile on, or else from the first one in view. It is off while
 * tiles are picked, whose bar has the key.
 */
export function GridSlideshow({
  of,
  grid,
  enabled,
}: {
  of: TileOpen
  grid: RefObject<HTMLElement | null>
  enabled: boolean
}) {
  const { header } = useHeaderSlots()
  const { start, dialog } = useSlideshow(of)
  const take = useRef<(event: KeyboardEvent) => void>(undefined)
  useEffect(() => {
    take.current = (event) => {
      if (!enabled || event.defaultPrevented || !isShortcut(event, SLIDESHOW_KEY) || ownsKeys(event.target)) return
      const top = header?.getBoundingClientRect().bottom ?? 0
      const tiles = [...(grid.current?.querySelectorAll<HTMLElement>('[data-asset-id]') ?? [])]
      const first =
        tiles.find((tile) => tile === document.activeElement) ??
        tiles.find((tile) => tile.getBoundingClientRect().bottom > top)
      if (!first) return
      event.preventDefault()
      start({ from: first.dataset.assetId })
    }
  })
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => take.current?.(event)
    document.addEventListener('keydown', onKey)
    return () => document.removeEventListener('keydown', onKey)
  }, [])
  return dialog
}
