import { type DragEvent, useRef, useState } from 'react'
import { toast } from 'sonner'

import { addDropped } from '@/components/upload/add-folder-files'
import type { Album } from '@/lib/api/schema.gen'
import { carriesAssets, takeAssets } from '@/lib/asset-drag'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { formatCount } from '@/lib/format'
import { carriesFiles } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

const accepts = (transfer: DataTransfer | null) => carriesAssets(transfer) || carriesFiles(transfer)

/**
 * Makes an element a place to drop on an album: dragged tiles are added to it, files are uploaded into it. `over`
 * says that a drag it takes is over the element.
 */
export function useAlbumDrop(album: Album) {
  const command = useBatchedCommand()
  const [over, setOver] = useState(false)
  // Enter and leave fire for every child the pointer crosses.
  const depth = useRef(0)

  const add = async (ids: readonly string[]) => {
    const { done } = await command.send(ids, (assetIds) => ({ type: 'addToAlbum', albumId: album.id, assetIds }))
    if (done.length > 0) {
      toast.success(m.album_added({ count: ids.length, shown: formatCount(ids.length), album: album.name }))
    }
  }

  return {
    over,
    handlers: {
      onDragEnter: (event: DragEvent) => {
        if (!accepts(event.dataTransfer)) return
        depth.current += 1
        setOver(true)
      },
      onDragOver: (event: DragEvent) => {
        if (!accepts(event.dataTransfer)) return
        event.preventDefault()
        event.dataTransfer.dropEffect = 'copy'
      },
      onDragLeave: (event: DragEvent) => {
        if (!accepts(event.dataTransfer)) return
        depth.current = Math.max(0, depth.current - 1)
        if (depth.current === 0) setOver(false)
      },
      onDrop: (event: DragEvent) => {
        if (!accepts(event.dataTransfer)) return
        event.preventDefault()
        depth.current = 0
        setOver(false)
        if (!carriesAssets(event.dataTransfer)) {
          addDropped(event.dataTransfer.items, album.id)
          return
        }
        const ids = takeAssets(event.dataTransfer)
        if (ids) void add(ids)
      },
    },
  }
}
