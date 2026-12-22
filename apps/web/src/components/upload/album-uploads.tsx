import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import { toast } from 'sonner'

import { albumsQuery } from '@/lib/api/endpoints'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { useUploads } from '@/lib/upload'
import { isActive } from '@/lib/upload/queue'
import { m } from '@/paraglide/messages'

/**
 * Adds files uploaded into an album to it, all at once when none of the album's uploads still runs. A failed upload
 * tried again later is added with the next.
 */
export function AlbumUploads() {
  const queryClient = useQueryClient()
  const { send } = useBatchedCommand()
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
      const { done } = await send(assetIds, (batch) => ({ type: 'addToAlbum', albumId, assetIds: batch }))
      if (done.length === 0) return
      const album = (await queryClient.ensureQueryData(albumsQuery)).find((entry) => entry.id === albumId)
      const count = assetIds.length
      if (album) toast.success(m.album_added({ count, shown: formatCount(count), album: album.name }))
    }
    for (const [albumId, { uploads, assets }] of ready) {
      if (running.has(albumId)) continue
      for (const id of uploads) added.current.add(id)
      add(albumId, [...assets]).catch(toastError)
    }
  }, [items, send, queryClient])

  return null
}
