import { useQuery } from '@tanstack/react-query'
import { ChevronRightIcon, CornerLeftUpIcon, FolderIcon } from 'lucide-react'
import { useState } from 'react'

import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { importFoldersQuery } from '@/lib/api/endpoints'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

import { folderName } from './folder-name'

/** Picks a folder below the one the server offers for imports. */
export function ServerFolderDialog({
  open,
  onOpenChange,
  choose,
  pending,
  onChosen,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** What the button that takes the folder says. */
  choose: string
  pending: boolean
  onChosen: (folder: string) => void
}) {
  const [path, setPath] = useState<readonly string[]>([])
  const folder = path.join('/')
  const found = useQuery({ ...importFoldersQuery(folder), enabled: open })
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{m.import_server_title()}</DialogTitle>
          <DialogDescription>{m.import_server_description()}</DialogDescription>
        </DialogHeader>
        <p className="text-sm font-medium wrap-anywhere" aria-live="polite">
          {folderName(folder)}
        </p>
        <ScrollArea className="h-64 rounded-2xl border">
          <div className="flex flex-col p-1.5">
            {path.length > 0 && (
              <Button variant="ghost" className="justify-start" onClick={() => setPath(path.slice(0, -1))}>
                <CornerLeftUpIcon data-icon="inline-start" />
                {m.import_server_up()}
              </Button>
            )}
            {found.isPending ? (
              <Skeleton className="m-1.5 h-24" />
            ) : found.isError ? (
              <div className="p-1.5">
                <LoadError error={found.error} onRetry={() => void found.refetch()} />
              </div>
            ) : (
              <>
                {found.data.folders.map((name) => (
                  <Button key={name} variant="ghost" className="justify-start" onClick={() => setPath([...path, name])}>
                    <FolderIcon data-icon="inline-start" />
                    <span className="flex-1 truncate text-left">{name}</span>
                    <ChevronRightIcon aria-hidden className="text-muted-foreground" />
                  </Button>
                ))}
                <p className="px-3 py-2 text-sm text-muted-foreground">
                  {m.import_server_files({ count: found.data.files, shown: formatCount(found.data.files) })}
                </p>
              </>
            )}
          </div>
        </ScrollArea>
        <DialogFooter>
          <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
          <Button disabled={pending || !found.isSuccess} onClick={() => onChosen(folder)}>
            {pending && <Spinner data-icon="inline-start" />}
            {choose}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
