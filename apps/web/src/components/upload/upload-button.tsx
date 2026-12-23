import { Link } from '@tanstack/react-router'
import { FilesIcon, FolderUpIcon, ImportIcon, UploadIcon } from 'lucide-react'
import { useRef } from 'react'

import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { uploads } from '@/lib/upload'
import { ACCEPTED_FILES, mediaOf } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

import { addFolderFiles } from './add-folder-files'

/** Opens the system's picker for files or a folder and queues what the user picks. */
export function UploadButton() {
  const files = useRef<HTMLInputElement>(null)
  const folder = useRef<HTMLInputElement>(null)
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger render={<Button variant="ghost" className="rounded-full max-lg:size-10 max-lg:px-0" />}>
          <UploadIcon aria-hidden />
          <span className="max-lg:sr-only">{m.upload_add()}</span>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-auto">
          <DropdownMenuItem onClick={() => files.current?.click()}>
            <FilesIcon />
            {m.upload_choose_files()}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => folder.current?.click()}>
            <FolderUpIcon />
            {m.upload_choose_folder()}
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem render={<Link to="/import" />}>
            <ImportIcon />
            {m.upload_import()}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {/* The pickers can be opened only through file inputs; they stay hidden behind the menu. */}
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
  )
}
