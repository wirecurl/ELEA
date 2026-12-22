import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import { toast } from 'sonner'

import { useAddToAlbum } from '@/components/albums/use-add-to-album'
import { albumsQuery } from '@/lib/api/endpoints'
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
  const { add } = useAddToAlbum()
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
    const addTo = async (albumId: string, assetIds: readonly string[]) => {
      const album = (await queryClient.ensureQueryData(albumsQuery)).find((entry) => entry.id === albumId)
      if (album) await add(album, assetIds)
      else toast.error(m.album_upload_gone())
    }
    for (const [albumId, { uploads, assets }] of ready) {
      if (running.has(albumId)) continue
      for (const id of uploads) added.current.add(id)
      addTo(albumId, [...assets]).catch(toastError)
    }
  }, [items, add, queryClient])

  return null
}
