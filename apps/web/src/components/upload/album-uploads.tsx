import { useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'
import { toast } from 'sonner'

import { useAddToAlbum } from '@/components/albums/use-add-to-album'
import { albumsQuery } from '@/lib/api/endpoints'
import { toastError } from '@/lib/toast-error'
import { uploads, useUploads } from '@/lib/upload'
import { m } from '@/paraglide/messages'

/** Adds files uploaded into an album to it, all at once when none of the album's uploads still runs. */
export function AlbumUploads() {
  const queryClient = useQueryClient()
  const { add } = useAddToAlbum()
  const items = useUploads()

  useEffect(() => {
    const addTo = async (albumId: string, assetIds: readonly string[]) => {
      const album = (await queryClient.ensureQueryData(albumsQuery)).find((entry) => entry.id === albumId)
      if (album) await add(album, assetIds)
      else toast.error(m.album_upload_gone())
    }
    // Any change to the uploads may finish an album's last one.
    for (const { albumId, assetIds } of uploads.takeReadyAlbums()) addTo(albumId, assetIds).catch(toastError)
  }, [items, add, queryClient])

  return null
}
