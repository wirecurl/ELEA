import { ImageIcon, ImagesIcon } from 'lucide-react'
import { toast } from 'sonner'

import type { Album } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import type { ActionEntry } from '@/lib/entries'
import { m } from '@/paraglide/messages'

/** The entries that have a photo in `album` stand for it, or no longer; only its owner has any. */
export function useAlbumCover(album: Album | undefined): (assetId: string) => ActionEntry[] {
  const command = useCommand()
  if (album?.role !== 'owner') return () => []
  return (assetId) => {
    const chosen = album.coverChosen && album.coverAssetId === assetId
    return [
      {
        key: 'cover',
        label: chosen ? m.album_cover_automatic() : m.album_cover_choose(),
        icon: chosen ? ImagesIcon : ImageIcon,
        run: () =>
          command.mutate(
            { type: 'setAlbumCover', albumId: album.id, assetId: chosen ? null : assetId },
            { onSuccess: () => toast.success(chosen ? m.album_cover_reset() : m.album_cover_chosen()) },
          ),
      },
    ]
  }
}
