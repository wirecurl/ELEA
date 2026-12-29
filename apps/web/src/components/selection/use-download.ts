import { useMutation } from '@tanstack/react-query'

import { createDownload, downloadUrl, MAX_DOWNLOAD } from '@/lib/api/endpoints'
import { formatCount } from '@/lib/format'
import { onceMade, save } from '@/lib/made-download'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/**
 * Downloads the originals the assets show as one ZIP archive, which the server streams while it writes it. `blocked`
 * says why it cannot.
 */
export function useDownload(assetIds: readonly string[]) {
  const download = useMutation({
    mutationFn: () => onceMade((signal) => createDownload({ assetIds: [...assetIds] }, signal)),
    onSuccess: (made) => made && save(downloadUrl(made.id)),
    onError: toastError,
  })
  return {
    blocked: assetIds.length > MAX_DOWNLOAD ? m.download_too_many({ shown: formatCount(MAX_DOWNLOAD) }) : undefined,
    start: () => {
      if (!download.isPending) download.mutate()
    },
  }
}
