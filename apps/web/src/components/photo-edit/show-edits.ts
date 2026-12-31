import type { QueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { assetQuery } from '@/lib/api/endpoints'
import type { Asset, PhotoEdit } from '@/lib/api/schema.gen'
import { type DrawnEdit, drawnEdits, holdDrawnEdit, MOST_DRAWN, releaseDrawnEdits } from '@/lib/drawn-edits'
import { sameEdit, UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { drawEdit, type Drawing } from './draw-edit'

/** How long a drawing may take; the editor stays open for it, and the server may be done by then. */
const DRAW_MS = 3_000

/** What an asset is to show: its edit, or the photo itself after a reset. */
export const editOf = (asset: Asset) => ({
  settings: asset.edit?.settings ?? UNEDITED,
  state: asset.edit?.state ?? 'ready',
})

export const tellFailed = () => toast.error(m.edit_not_drawn(), { id: 'edit-not-drawn' })

const inTime = (drawing: Promise<Drawing | undefined>) => {
  let timer: ReturnType<typeof setTimeout>
  const late = new Promise<undefined>((resolve) => {
    timer = setTimeout(() => resolve(undefined), DRAW_MS)
  })
  return Promise.race([drawing, late]).finally(() => clearTimeout(timer))
}

/** A drawing ready to be shown. */
export async function shownDrawing({ picture, aspect }: Drawing, edit: PhotoEdit): Promise<DrawnEdit> {
  const url = URL.createObjectURL(picture)
  const image = new Image()
  image.src = url
  await image.decode()
  return { edit, url, image, aspect }
}

async function draw(queryClient: QueryClient, id: string, small: boolean): Promise<void> {
  // The command has marked what is known of the asset as old, so this is as it left it.
  const asset = await queryClient.fetchQuery({ ...assetQuery(id), staleTime: Infinity })
  const { settings, state } = editOf(asset)
  const held = drawnEdits().get(id)
  if (state === 'failed') {
    // One that is held is let go, and told about, by those who watch it.
    if (!held) tellFailed()
    return
  }
  // Among many the server's own picture is as good as there.
  if ((held && sameEdit(held.edit, settings)) || (small && state === 'ready')) return
  const drawing = await inTime(drawEdit(asset, settings, small, queryClient))
  if (!drawing) {
    if (held) releaseDrawnEdits([[id, held]])
    return
  }
  holdDrawnEdit(id, await shownDrawing(drawing, settings))
}

const turns = new Map<string, Promise<void>>()

/** Whether a photo is being drawn. */
export const isDrawing = (id: string) => turns.has(id)

/**
 * Draws a photo as its last edit has it and shows that until the server's picture is there. Several drawings of a photo
 * come one after the other, so the last one stays. Without one the photo shows what it did before.
 */
export function showEdit(queryClient: QueryClient, id: string, small = false): Promise<void> {
  const turn = (turns.get(id) ?? Promise.resolve())
    .then(() => draw(queryClient, id, small))
    .catch(() => undefined)
    .then(() => {
      if (turns.get(id) === turn) turns.delete(id)
    })
  turns.set(id, turn)
  return turn
}

/** Those of `ids` whose tiles are on screen. */
function onScreen(ids: readonly string[]): string[] {
  const wanted = new Set(ids)
  const seen = [...document.querySelectorAll<HTMLElement>('[data-asset-id]')]
    .filter((tile) => {
      const { top, bottom } = tile.getBoundingClientRect()
      return bottom > 0 && top < window.innerHeight
    })
    .map((tile) => tile.dataset.assetId)
    .filter((id) => id !== undefined && wanted.has(id))
  return [...new Set(seen)].filter((id) => id !== undefined).slice(0, MOST_DRAWN)
}

/** Shows the edits just made of `ids`: a single one is there once this is done, many follow one after the other. */
export async function showEdits(queryClient: QueryClient, ids: readonly string[]): Promise<void> {
  const [only] = ids
  if (only !== undefined && ids.length === 1) return showEdit(queryClient, only)
  const drawAll = async () => {
    for (const id of onScreen(ids)) await showEdit(queryClient, id, true)
  }
  void drawAll()
}
