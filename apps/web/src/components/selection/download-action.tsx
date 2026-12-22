import { useMutation } from '@tanstack/react-query'
import { DownloadIcon } from 'lucide-react'

import { createDownload, downloadUrl, MAX_DOWNLOAD } from '@/lib/api/endpoints'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ActionButton } from './action-button'

/** Downloads the originals the assets show as one ZIP archive, which the server streams while it writes it. */
export function DownloadAction({ assetIds }: { assetIds: readonly string[] }) {
  const download = useMutation({
    mutationFn: () => createDownload({ assetIds: [...assetIds] }),
    onSuccess: ({ id }) => {
      // A link with `download` leaves the page alone, also when the server answers with an error instead.
      const link = document.createElement('a')
      link.href = downloadUrl(id)
      link.download = ''
      link.click()
    },
    onError: toastError,
  })
  return (
    <ActionButton
      label={m.action_download()}
      icon={DownloadIcon}
      blocked={assetIds.length > MAX_DOWNLOAD ? m.download_too_many({ shown: formatCount(MAX_DOWNLOAD) }) : undefined}
      onClick={() => !download.isPending && download.mutate()}
    />
  )
}
