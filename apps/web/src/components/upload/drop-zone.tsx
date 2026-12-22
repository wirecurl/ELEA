import { ImageUpIcon } from 'lucide-react'
import { useEffect, useState } from 'react'
import { toast } from 'sonner'

import { uploads } from '@/lib/upload'
import { dropped, readFolders } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

import { addFolderFiles } from './add-folder-files'

const carriesFiles = (event: DragEvent) => event.dataTransfer?.types.includes('Files') === true

/** Takes files dropped anywhere on the page while it is shown, with an overlay while they are dragged over it. */
export function FileDropZone() {
  const [dragging, setDragging] = useState(false)

  useEffect(() => {
    // Enter and leave fire for every element the pointer crosses; the count says when it has left the page.
    let depth = 0
    const enter = (event: DragEvent) => {
      if (!carriesFiles(event)) return
      depth += 1
      setDragging(true)
    }
    const over = (event: DragEvent) => {
      if (!carriesFiles(event) || !event.dataTransfer) return
      event.preventDefault()
      event.dataTransfer.dropEffect = 'copy'
    }
    const leave = (event: DragEvent) => {
      if (!carriesFiles(event)) return
      depth = Math.max(0, depth - 1)
      if (depth === 0) setDragging(false)
    }
    const drop = (event: DragEvent) => {
      if (!carriesFiles(event) || !event.dataTransfer) return
      event.preventDefault()
      depth = 0
      setDragging(false)
      const { files, folders } = dropped(event.dataTransfer.items)
      uploads.add(files)
      if (folders.length > 0) readFolders(folders).then(addFolderFiles, () => toast.error(m.upload_folder_unreadable()))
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
  }, [])

  if (!dragging) return null
  return (
    <div
      role="status"
      className="pointer-events-none fixed inset-0 z-40 flex bg-background/80 p-4 backdrop-blur-sm duration-100 animate-in fade-in-0 motion-reduce:animate-none sm:p-8"
    >
      <div className="flex flex-1 flex-col items-center justify-center gap-3 rounded-4xl border-2 border-dashed border-primary text-center">
        <ImageUpIcon aria-hidden className="size-10 text-primary" />
        <p className="text-headline">{m.upload_drop_title()}</p>
        <p className="max-w-sm text-sm text-muted-foreground">{m.upload_drop_description()}</p>
      </div>
    </div>
  )
}
