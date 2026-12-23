import type { InfiniteData, QueryClient } from '@tanstack/react-query'

import { guestFilesQuery } from '@/lib/api/endpoints'
import type { GuestBatch, GuestFile, GuestFileFilter, GuestFilePage } from '@/lib/api/schema.gen'
import { formatDate, formatDuration, formatList } from '@/lib/format'
import type { GridAsset } from '@/lib/timeline/layout'
import { m } from '@/paraglide/messages'

type Pages = InfiniteData<GuestFilePage, number>

/** A file of a guest with the batch it came in. */
export interface SentFile extends GuestFile {
  batch: GuestBatch
}

/** The loaded files in order, each once: deciding about some moves others up into the page before. */
export function sentFiles(data: Pages | undefined): SentFile[] {
  const files = new Map<string, SentFile>()
  for (const page of data?.pages ?? []) {
    const batches = new Map(page.batches.map((batch) => [batch.id, batch]))
    for (const file of page.files) {
      const batch = batches.get(file.batchId)
      if (batch && !files.has(file.id)) files.set(file.id, { ...file, batch })
    }
  }
  return [...files.values()]
}

export const guestTileOf = (file: SentFile): GridAsset => ({
  id: file.id,
  kind: file.kind ?? 'image',
  aspectRatio: file.width && file.height ? file.width / file.height : 1,
  thumbhash: file.thumbhash,
  capture: file.takenAt ? { local: file.takenAt } : null,
  durationMs: file.durationMs,
  favourite: false,
  livePhoto: false,
  raw: false,
  picture: file.state === 'ready' ? undefined : file.state === 'checking' ? 'awaited' : 'missing',
})

/** What the user has already of what a guest sent. */
export function duplicateText({ duplicate }: GuestFile): string | undefined {
  if (!duplicate) return undefined
  if (duplicate.trashed) return duplicate.exact ? m.guests_duplicate_trashed() : m.guests_similar_trashed()
  return duplicate.exact ? m.guests_duplicate() : m.guests_similar()
}

/** What the foot of a tile says of a file, beside what its badges show. */
export function guestNote(file: GuestFile): string | undefined {
  if (file.state === 'checking') return m.guests_checking()
  if (file.state === 'unreadable') return m.guests_unreadable()
  const notes = [file.refusedAt && m.guests_deleted_on({ date: formatDate(file.deletedAt) }), duplicateText(file)]
  const shown = notes.filter((note) => typeof note === 'string')
  if (shown.length === 0) return undefined
  // A note takes the place of the badge with the length.
  return [...(file.durationMs ? [formatDuration(file.durationMs)] : []), ...shown].join(' · ')
}

/** Through which link a batch came, and where it goes. */
export const batchText = ({ album, linkLabel }: GuestBatch) =>
  [
    album ? m.guests_for_album({ album: album.name }) : m.guests_album_gone(),
    linkLabel && m.guests_through({ link: linkLabel }),
  ]
    .filter(Boolean)
    .join(' · ')

/** The albums files go to, for a message about them. */
export const albumsOf = (files: readonly SentFile[]) =>
  formatList([...new Set(files.flatMap(({ batch }) => batch.album?.name ?? []))])

/** Takes files off a list at once; the server's own answer follows. */
export function dropFromList(queryClient: QueryClient, show: GuestFileFilter, ids: ReadonlySet<string>) {
  queryClient.setQueryData<Pages>(
    guestFilesQuery(show).queryKey,
    (data) =>
      data && {
        ...data,
        pages: data.pages.map((page) => ({ ...page, files: page.files.filter((file) => !ids.has(file.id)) })),
      },
  )
}
