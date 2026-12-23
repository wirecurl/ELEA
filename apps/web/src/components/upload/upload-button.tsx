import { ImportIcon, UploadIcon } from 'lucide-react'

import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { m } from '@/paraglide/messages'

import { useUploadPickers } from './use-upload-pickers'

/** Asks for the files or the folder to upload, or leads to the import of a whole library. */
export function UploadButton() {
  const pickers = useUploadPickers()
  const toImport = { key: 'import', label: m.upload_import(), icon: ImportIcon, link: { to: '/import' } } as const
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger render={<Button variant="ghost" className="rounded-full max-lg:size-10 max-lg:px-0" />}>
          <UploadIcon aria-hidden />
          <span className="max-lg:sr-only">{m.upload_add()}</span>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className={MENU_WIDTH}>
          <MenuEntries kind="dropdown" groups={[pickers.entries, [toImport]]} />
        </DropdownMenuContent>
      </DropdownMenu>
      {pickers.inputs}
    </>
  )
}
