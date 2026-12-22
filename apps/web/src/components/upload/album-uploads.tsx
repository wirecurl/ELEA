import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import { toast } from 'sonner'

import { albumsQuery } from '@/lib/api/endpoints'
import { inBatches } from '@/lib/commands/send'
import { useCommand } from '@/lib/commands/use-command'
import { formatCount } from '@/lib/format'
import { useUploads } from '@/lib/upload'
import { isActive } from '@/lib/upload/queue'
import { m } from '@/paraglide/messages'

/**
 * Adds files uploaded into an album to it, all at once when none of the album's uploads still runs. A failed upload
 * tried again later is added with the next.
 */
export function AlbumUploads() {
  const queryClient = useQueryClient()
  const { mutateAsync } = useCommand()
  const items = useUploads()
  const added = useRef(new Set<string>())

  useEffect(() => {
    const running = new Set<string>()
    const ready = new Map<string, { uploads: string[]; assets: Set<string> }>()
    for (const item of items) {
      if (item.albumId === undefined) continue
      if (isActive(item)) running.add(item.albumId)
      if (item.assetId === undefined || added.current.has(item.id)) continue
      const album = ready.get(item.albumId) ?? { uploads: [], assets: new Set() }
      album.uploads.push(item.id)
      album.assets.add(item.assetId)
      ready.set(item.albumId, album)
    }
    const add = async (albumId: string, assetIds: readonly string[]) => {
      for (const batch of inBatches(assetIds)) await mutateAsync({ type: 'addToAlbum', albumId, assetIds: batch })
      const album = (await queryClient.ensureQueryData(albumsQuery)).find((entry) => entry.id === albumId)
      const count = assetIds.length
      if (album) toast.success(m.album_added({ count, shown: formatCount(count), album: album.name }))
    }
    for (const [albumId, { uploads, assets }] of ready) {
      if (running.has(albumId)) continue
      for (const id of uploads) added.current.add(id)
      // The command's own error handling has said what went wrong.
      add(albumId, [...assets]).catch(() => undefined)
    }
  }, [items, mutateAsync, queryClient])

  return null
}
