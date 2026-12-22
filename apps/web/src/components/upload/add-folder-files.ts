import { toast } from 'sonner'

import { formatCount } from '@/lib/format'
import { uploads } from '@/lib/upload'
import { dropped, type DroppedItem, type FolderFiles, readFolders } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

/** Queues the photos and videos found in folders and says what was left out. */
export function addFolderFiles({ files, skipped }: FolderFiles, albumId?: string) {
  if (skipped > 0) toast(m.upload_folder_skipped({ count: skipped, shown: formatCount(skipped) }))
  else if (files.length === 0) toast(m.upload_folder_empty())
  uploads.add(files, albumId)
}

/** Queues the files and the photos and videos in the folders of a drop, with `albumId` into that album too. */
export function addDropped(items: ArrayLike<DroppedItem>, albumId?: string) {
  const { files, folders } = dropped(items)
  uploads.add(files, albumId)
  if (folders.length > 0) {
    readFolders(folders).then(
      (found) => addFolderFiles(found, albumId),
      () => toast.error(m.upload_folder_unreadable()),
    )
  }
}
