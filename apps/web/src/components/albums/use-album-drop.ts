import { type DragEvent, useRef, useState } from 'react'

import { addDropped } from '@/components/upload/add-folder-files'
import { canAddTo } from '@/lib/albums'
import type { Album } from '@/lib/api/schema.gen'
import { carriesAssets, takeAssets } from '@/lib/asset-drag'
import { carriesFiles } from '@/lib/upload/dropped'

import { useAddToAlbum } from './use-add-to-album'

/**
 * Makes an element a place to drop on an album: dragged tiles are added to it, files are uploaded into it. `over`
 * says that a drag it takes is over the element. An album the user only looks at takes nothing.
 */
export function useAlbumDrop(album: Album) {
  const { add } = useAddToAlbum()
  const [over, setOver] = useState(false)
  // Enter and leave fire for every child the pointer crosses.
  const depth = useRef(0)
  const accepts = (transfer: DataTransfer | null) =>
    canAddTo(album) && (carriesAssets(transfer) || carriesFiles(transfer))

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
        if (ids) void add(album, ids)
      },
    },
  }
}
