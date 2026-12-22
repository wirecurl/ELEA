import { type DragEvent, useRef, useState } from 'react'
import { toast } from 'sonner'

import type { Album } from '@/lib/api/schema.gen'
import { carriesAssets, takeAssets } from '@/lib/asset-drag'
import { inBatches } from '@/lib/commands/send'
import { useCommand } from '@/lib/commands/use-command'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** Makes an element a place to drop tiles on an album, which adds them to it. `over` says that tiles are over it. */
export function useAlbumDrop(album: Album) {
  const { mutateAsync } = useCommand()
  const [over, setOver] = useState(false)
  // Enter and leave fire for every child the pointer crosses.
  const depth = useRef(0)

  const add = async (ids: readonly string[]) => {
    try {
      for (const assetIds of inBatches(ids)) await mutateAsync({ type: 'addToAlbum', albumId: album.id, assetIds })
    } catch {
      // The command's own error handling has said what went wrong.
      return
    }
    toast.success(m.album_added({ count: ids.length, shown: formatCount(ids.length), album: album.name }))
  }

  return {
    over,
    handlers: {
      onDragEnter: (event: DragEvent) => {
        if (!carriesAssets(event.dataTransfer)) return
        depth.current += 1
        setOver(true)
      },
      onDragOver: (event: DragEvent) => {
        if (!carriesAssets(event.dataTransfer)) return
        event.preventDefault()
        event.dataTransfer.dropEffect = 'copy'
      },
      onDragLeave: (event: DragEvent) => {
        if (!carriesAssets(event.dataTransfer)) return
        depth.current = Math.max(0, depth.current - 1)
        if (depth.current === 0) setOver(false)
      },
      onDrop: (event: DragEvent) => {
        if (!carriesAssets(event.dataTransfer)) return
        event.preventDefault()
        depth.current = 0
        setOver(false)
        const ids = takeAssets(event.dataTransfer)
        if (ids) void add(ids)
      },
    },
  }
}
