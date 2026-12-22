import { toast } from 'sonner'

import { formatCount } from '@/lib/format'
import { uploads } from '@/lib/upload'
import type { FolderFiles } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'

/** Queues the photos and videos found in folders and says what was left out. */
export function addFolderFiles({ files, skipped }: FolderFiles) {
  if (skipped > 0) toast(m.upload_folder_skipped({ count: skipped, shown: formatCount(skipped) }))
  else if (files.length === 0) toast(m.upload_folder_empty())
  uploads.add(files)
}
