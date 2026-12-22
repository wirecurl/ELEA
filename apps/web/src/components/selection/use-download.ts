import { useMutation } from '@tanstack/react-query'

import { createDownload, downloadUrl, MAX_DOWNLOAD } from '@/lib/api/endpoints'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/**
 * Downloads the originals the assets show as one ZIP archive, which the server streams while it writes it. `blocked`
 * says why it cannot.
 */
export function useDownload(assetIds: readonly string[]) {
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
  return {
    blocked: assetIds.length > MAX_DOWNLOAD ? m.download_too_many({ shown: formatCount(MAX_DOWNLOAD) }) : undefined,
    start: () => {
      if (!download.isPending) download.mutate()
    },
  }
}
