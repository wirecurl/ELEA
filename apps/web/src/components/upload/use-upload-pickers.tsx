import { FilesIcon, FolderUpIcon } from 'lucide-react'
import { type ReactNode, useRef } from 'react'

import type { ActionEntry } from '@/lib/entries'
import { uploads } from '@/lib/upload'
import { ACCEPTED_FILES, mediaOf } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

import { addFolderFiles } from './add-folder-files'

/** Opens the system's picker for files or a folder and queues what the user picks. `inputs` must stay rendered. */
export function useUploadPickers(): { entries: ActionEntry[]; inputs: ReactNode } {
  const files = useRef<HTMLInputElement>(null)
  const folder = useRef<HTMLInputElement>(null)
  return {
    entries: [
      { key: 'files', label: m.upload_choose_files(), icon: FilesIcon, run: () => files.current?.click() },
      { key: 'folder', label: m.upload_choose_folder(), icon: FolderUpIcon, run: () => folder.current?.click() },
    ],
    // The pickers can be opened only through file inputs; they stay hidden behind the menu.
    inputs: (
      <>
        <input
          ref={files}
          type="file"
          multiple
          accept={ACCEPTED_FILES}
          hidden
          onChange={(event) => {
            uploads.add(event.currentTarget.files ?? [])
            event.currentTarget.value = ''
          }}
        />
        <input
          ref={(input) => {
            if (input) input.webkitdirectory = true
            folder.current = input
          }}
          type="file"
          multiple
          hidden
          onChange={(event) => {
            const picked = Array.from(event.currentTarget.files ?? [], (file) => ({
              file,
              path: file.webkitRelativePath,
            }))
            addFolderFiles(mediaOf(picked))
            event.currentTarget.value = ''
          }}
        />
      </>
    ),
  }
}
