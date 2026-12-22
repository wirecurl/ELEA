import { DownloadIcon } from 'lucide-react'

import { m } from '@/paraglide/messages'

import { ActionButton } from './action-button'
import { useDownload } from './use-download'

/** The download of `useDownload` as a toolbar button. */
export function DownloadAction({ assetIds }: { assetIds: readonly string[] }) {
  const download = useDownload(assetIds)
  return (
    <ActionButton label={m.action_download()} icon={DownloadIcon} blocked={download.blocked} onClick={download.start} />
  )
}
