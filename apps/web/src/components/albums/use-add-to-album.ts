import { toast } from 'sonner'

import type { Album } from '@/lib/api/schema.gen'
import type { BatchResult } from '@/lib/commands/batches'
import { useAlbumUndo } from '@/lib/commands/use-album-undo'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/**
 * Adds assets to an album in batches. Assets in the trash are left out and named in a toast of their own; they stay
 * in the trash, since only the user restores them.
 */
export function useAddToAlbum() {
  const command = useBatchedCommand()
  const undo = useAlbumUndo()

  const add = async (album: Pick<Album, 'id' | 'name'>, ids: readonly string[]): Promise<BatchResult> => {
    const result = await command.send(ids, (assetIds) => ({ type: 'addToAlbum', albumId: album.id, assetIds }), {
      leaveOut: 'asset_trashed',
    })
    if (result.done.length > 0) {
      toast.success(m.album_added({ album: album.name }), { action: undo(result.answers) })
    }
    const trashed = result.leftOut.length
    if (trashed > 0) toast.warning(m.album_trashed({ count: trashed, shown: formatCount(trashed), album: album.name }))
    return result
  }

  return { pending: command.pending, add }
}
