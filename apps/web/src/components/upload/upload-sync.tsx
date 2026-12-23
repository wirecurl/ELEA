import { useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import { importUploads, useImportUpload } from '@/lib/import'
import { savedUploads, uploads, useUploads } from '@/lib/upload'
import { isActive } from '@/lib/upload/queue'

/** Files that finish within this time refresh the timeline together. */
const REFRESH_DELAY_MS = 1_000

/**
 * Shows new uploads in the timeline, asks before the tab closes while uploads still run, and keeps the user's
 * unfinished uploads apart from those of others who use the browser. The files of an import count as well.
 */
export function UploadSync({ user }: { user: string }) {
  const queryClient = useQueryClient()
  const importing = useImportUpload()?.active === true
  const active = useUploads().some(isActive) || importing

  useEffect(() => {
    savedUploads.setUser(user)
    return () => {
      savedUploads.setUser(undefined)
      importUploads.stop()
    }
  }, [user])

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined
    const assets = new Set<string>()
    const unsubscribe = uploads.onUploaded(({ assetId }) => {
      assets.add(assetId)
      timer ??= setTimeout(() => {
        timer = undefined
        void queryClient.invalidateQueries({ queryKey: ['timeline'] })
        for (const id of assets) void queryClient.invalidateQueries({ queryKey: ['assets', id] })
        assets.clear()
      }, REFRESH_DELAY_MS)
    })
    return () => {
      unsubscribe()
      clearTimeout(timer)
    }
  }, [queryClient])

  useEffect(() => {
    if (!active) return
    const warn = (event: BeforeUnloadEvent) => event.preventDefault()
    window.addEventListener('beforeunload', warn)
    return () => window.removeEventListener('beforeunload', warn)
  }, [active])

  return null
}
