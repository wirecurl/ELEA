import { FileArchiveIcon, FolderUpIcon, HardDriveIcon } from 'lucide-react'
import { type DragEvent, type ReactNode, useRef, useState } from 'react'
import { cn } from 'cn'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import { formatCount } from '@/lib/format'
import { ACCEPTED_ARCHIVES, importable, picked } from '@/lib/import/files'
import { carriesFiles, dropped, filesIn, type FoundFile } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

/** Hands on what an import can use of the picked files, and says when some stay behind or none is left. */
function handOn(found: readonly FoundFile[], onPicked: (files: FoundFile[]) => void) {
  if (found.length === 0) return
  const { files, skipped } = importable(found)
  if (files.length === 0) {
    toast.error(m.import_nothing_picked())
    return
  }
  if (skipped > 0) toast.info(m.import_left_behind({ count: skipped, shown: formatCount(skipped) }))
  onPicked(files)
}

/** Buttons that open the system's picker for archives and for a folder. */
export function PickFiles({
  onPicked,
  disabled,
  secondary = false,
  onServerFolder,
}: {
  onPicked: (found: FoundFile[]) => void
  disabled?: boolean
  /** Leaves it to another button to be the main one. */
  secondary?: boolean
  /** Offers the server's folder as well. */
  onServerFolder?: () => void
}) {
  const archives = useRef<HTMLInputElement>(null)
  const folder = useRef<HTMLInputElement>(null)
  return (
    <div className="flex flex-wrap gap-2">
      <Button variant={secondary ? 'outline' : 'default'} disabled={disabled} onClick={() => archives.current?.click()}>
        <FileArchiveIcon data-icon="inline-start" />
        {m.import_choose_archives()}
      </Button>
      <Button variant="outline" disabled={disabled} onClick={() => folder.current?.click()}>
        <FolderUpIcon data-icon="inline-start" />
        {m.import_choose_folder()}
      </Button>
      {onServerFolder && (
        <Button variant="outline" disabled={disabled} onClick={onServerFolder}>
          <HardDriveIcon data-icon="inline-start" />
          {m.import_choose_server_folder()}
        </Button>
      )}
      {/* The pickers can be opened only through file inputs; they stay hidden behind the buttons. */}
      <input
        ref={archives}
        type="file"
        multiple
        accept={ACCEPTED_ARCHIVES}
        hidden
        onChange={(event) => {
          handOn(picked(event.currentTarget.files), onPicked)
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
          handOn(picked(event.currentTarget.files), onPicked)
          event.currentTarget.value = ''
        }}
      />
    </div>
  )
}

/** Takes archives and folders dropped on it. */
export function DropArea({ onPicked, children }: { onPicked: (found: FoundFile[]) => void; children: ReactNode }) {
  const [over, setOver] = useState(false)
  const take = async (transfer: DataTransfer) => {
    // The items are gone once the handler has returned.
    const { files, folders } = dropped(transfer.items)
    handOn([...picked(files), ...(await filesIn(folders))], onPicked)
  }
  return (
    <div
      className={cn(
        'flex flex-col gap-4 rounded-3xl border-2 border-dashed p-5 transition-colors duration-100 sm:p-6',
        over && 'border-primary bg-primary/5',
      )}
      onDragOver={(event: DragEvent) => {
        if (!carriesFiles(event.dataTransfer)) return
        event.preventDefault()
        setOver(true)
      }}
      onDragLeave={(event: DragEvent) => {
        if (!(event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget))) setOver(false)
      }}
      onDrop={(event: DragEvent) => {
        if (!carriesFiles(event.dataTransfer)) return
        event.preventDefault()
        setOver(false)
        void take(event.dataTransfer)
      }}
    >
      {children}
    </div>
  )
}
