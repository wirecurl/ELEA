import { ImageUpIcon } from 'lucide-react'
import { useEffect, useState } from 'react'

import type { Album } from '@/lib/api/schema.gen'
import { carriesFiles } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

import { addDropped } from './add-folder-files'

/**
 * Takes files dropped anywhere on the page while it is shown, into `album` when given, with an overlay while they are
 * dragged over it. The overlay leaves the sidebar free, whose albums take files themselves.
 */
export function FileDropZone({ album }: { album?: Album }) {
  const [left, setLeft] = useState<number>()
  const albumId = album?.id

  useEffect(() => {
    // Enter and leave fire for every element the pointer crosses; the count says when it has left the page.
    let depth = 0
    const enter = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer)) return
      depth += 1
      setLeft(document.querySelector('[data-slot="sidebar-inset"]')?.getBoundingClientRect().left ?? 0)
    }
    const over = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer) || !event.dataTransfer) return
      event.preventDefault()
      event.dataTransfer.dropEffect = 'copy'
    }
    const leave = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer)) return
      depth = Math.max(0, depth - 1)
      if (depth === 0) setLeft(undefined)
    }
    const drop = (event: DragEvent) => {
      if (!carriesFiles(event.dataTransfer) || !event.dataTransfer) return
      depth = 0
      setLeft(undefined)
      // An album in the sidebar took the files already.
      if (event.defaultPrevented) return
      event.preventDefault()
      addDropped(event.dataTransfer.items, albumId)
    }
    window.addEventListener('dragenter', enter)
    window.addEventListener('dragover', over)
    window.addEventListener('dragleave', leave)
    window.addEventListener('drop', drop)
    return () => {
      window.removeEventListener('dragenter', enter)
      window.removeEventListener('dragover', over)
      window.removeEventListener('dragleave', leave)
      window.removeEventListener('drop', drop)
    }
  }, [albumId])

  if (left === undefined) return null
  return (
    <div
      role="status"
      className="pointer-events-none fixed inset-y-0 right-0 z-40 flex bg-background/80 p-4 backdrop-blur-sm duration-100 animate-in fade-in-0 motion-reduce:animate-none sm:p-8"
      style={{ left }}
    >
      <div className="flex flex-1 flex-col items-center justify-center gap-3 rounded-4xl border-2 border-dashed border-primary text-center">
        <ImageUpIcon aria-hidden className="size-10 text-primary" />
        <p className="text-headline">{album ? m.album_drop_title({ album: album.name }) : m.upload_drop_title()}</p>
        <p className="max-w-sm text-sm text-muted-foreground">
          {album ? m.album_drop_description() : m.upload_drop_description()}
        </p>
      </div>
    </div>
  )
}
