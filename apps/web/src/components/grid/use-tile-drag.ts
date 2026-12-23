import { type DragEvent, type PointerEvent, useRef } from 'react'

import { putAssets } from '@/lib/asset-drag'
import { formatCount } from '@/lib/format'

/** The side of the drag preview, in pixels. */
const PREVIEW = 80

/**
 * Lets tiles be dragged onto an album: a tile that is part of the selection carries the whole selection, any other
 * tile itself. A touch scrolls and long-presses instead, so it never starts a drag.
 */
export function useTileDrag({
  assetOf,
  picked,
  carries = () => true,
}: {
  /** The asset whose tile holds `element`. */
  assetOf: (element: Element) => string | undefined
  picked: readonly string[]
  /** Whether an asset may be dragged; the others of a selection stay behind. */
  carries?: (id: string) => boolean
}) {
  const pointer = useRef('')
  return {
    onPointerDown: (event: PointerEvent) => {
      pointer.current = event.pointerType
    },
    onDragStart: (event: DragEvent) => {
      const tile = event.target instanceof Element ? event.target : undefined
      const id = tile && assetOf(tile)
      if (!tile || id === undefined) return
      if (pointer.current === 'touch' || !carries(id)) {
        event.preventDefault()
        return
      }
      const ids = picked.includes(id) ? picked.filter(carries) : [id]
      putAssets(event.dataTransfer, ids)
      event.dataTransfer.effectAllowed = 'copyLink'
      showPreview(event.dataTransfer, tile, ids.length)
    },
  }
}

/** The tile's thumbnail under the pointer, as a pile with the count when it carries more than one asset. */
function showPreview(transfer: DataTransfer, tile: Element, count: number) {
  const preview = document.createElement('div')
  preview.className = 'pointer-events-none fixed top-0 -left-full p-2'
  const stack = document.createElement('div')
  stack.className = 'relative'
  stack.style.width = stack.style.height = `${PREVIEW}px`
  if (count > 1) {
    const behind = document.createElement('div')
    behind.className =
      'absolute inset-0 translate-x-1.5 translate-y-1.5 rotate-3 rounded-xl bg-muted ring-2 ring-background'
    stack.append(behind)
  }
  const copy = tile.querySelector('img')?.cloneNode()
  const picture = copy instanceof HTMLImageElement ? copy : document.createElement('div')
  picture.className = 'relative size-full rounded-xl bg-muted object-cover shadow-lg ring-2 ring-background'
  stack.append(picture)
  if (count > 1) {
    const badge = document.createElement('span')
    badge.className =
      'absolute -top-2 -right-2 flex h-6 min-w-6 items-center justify-center rounded-full bg-primary px-1.5 text-xs font-semibold text-primary-foreground tabular-nums shadow'
    badge.textContent = formatCount(count)
    stack.append(badge)
  }
  preview.append(stack)
  document.body.append(preview)
  transfer.setDragImage(preview, PREVIEW / 2, PREVIEW / 2)
  // The browser takes its picture of the preview once this event is handled.
  setTimeout(() => preview.remove())
}
