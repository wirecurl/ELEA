import { useSyncExternalStore } from 'react'

import type { PhotoEdit } from './api/schema.gen'

/** The picture of an edit that this browser has drawn, in place of the server's until that is there. */
export interface DrawnEdit {
  edit: PhotoEdit
  /** Of the picture as a blob. */
  url: string
  /** The picture itself, held so that it stays decoded and shows in the frame it is asked for. */
  image: HTMLImageElement
  /** Its width over its height. */
  aspect: number
}

/** By the id of the asset, the oldest first. */
export type DrawnEdits = ReadonlyMap<string, DrawnEdit>

/** About a screen of tiles. */
export const MOST_DRAWN = 40

let drawn: DrawnEdits = new Map()
const listeners = new Set<() => void>()

function change(next: [string, DrawnEdit][]) {
  const before = drawn
  drawn = new Map(next.slice(-MOST_DRAWN))
  for (const listener of listeners) listener()
  for (const [id, { url }] of before) if (drawn.get(id)?.url !== url) URL.revokeObjectURL(url)
}

export const drawnEdits = () => drawn

export const holdDrawnEdit = (id: string, entry: DrawnEdit) =>
  change([...[...drawn].filter(([held]) => held !== id), [id, entry]])

/** Lets go of pictures, unless others have taken their place meanwhile. */
export function releaseDrawnEdits(entries: Iterable<[string, DrawnEdit]>) {
  const gone = [...entries].filter(([id, entry]) => drawn.get(id) === entry).map(([id]) => id)
  if (gone.length > 0) change([...drawn].filter(([id]) => !gone.includes(id)))
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export const useDrawnEdits = () => useSyncExternalStore(subscribe, drawnEdits)

/** Follows a single asset, so that others do not matter to it. */
export const useDrawnEdit = (id: string) => useSyncExternalStore(subscribe, () => drawn.get(id))

/** Assets in the shape of the pictures shown of them; the same array while none of them is drawn here. */
export function inDrawnShape<A extends { id: string; aspectRatio: number }>(assets: readonly A[], edits: DrawnEdits) {
  if (!assets.some(({ id }) => edits.has(id))) return assets
  return assets.map((asset) => ({ ...asset, aspectRatio: edits.get(asset.id)?.aspect ?? asset.aspectRatio }))
}
