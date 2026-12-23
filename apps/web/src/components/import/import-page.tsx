import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import { LoadError } from '@/components/load-error'
import { SectionPage } from '@/components/section'
import { Skeleton } from '@/components/ui/skeleton'
import { importsQuery } from '@/lib/api/endpoints'
import { useImportUpload } from '@/lib/import'
import { isAtWork, isOver } from '@/lib/import/state'

import { NewImport } from './new-import'
import { OpenImport } from './open-import'
import { PastImports } from './past-imports'

/** How often the imports are read again while the server works on one. */
export const POLL_MS = 2000

/** Bringing photos from Google Photos, a disk or a folder: the import that is open, or a new one, and those before. */
export function ImportPage() {
  const queryClient = useQueryClient()
  const upload = useImportUpload()
  const imports = useQuery({
    ...importsQuery,
    refetchInterval: (query) => (query.state.data?.imports.some(isAtWork) ? POLL_MS : false),
  })
  const uploading = upload?.active === true
  // The end of the upload moves the import on.
  useEffect(() => {
    if (!uploading) void queryClient.invalidateQueries({ queryKey: importsQuery.queryKey })
  }, [queryClient, uploading])

  if (imports.isPending) {
    return (
      <SectionPage>
        <Skeleton className="h-96" />
      </SectionPage>
    )
  }
  if (imports.isError) {
    return (
      <SectionPage>
        <LoadError error={imports.error} onRetry={() => void imports.refetch()} />
      </SectionPage>
    )
  }
  const { imports: all, folderAvailable } = imports.data
  const open = all.find((one) => !isOver(one))
  const past = all.filter(isOver)
  return (
    <SectionPage>
      {open ? (
        <OpenImport current={open} upload={upload?.importId === open.id ? upload : undefined} />
      ) : (
        <NewImport folderAvailable={folderAvailable} />
      )}
      {past.length > 0 && <PastImports imports={past} canUndo={open === undefined} />}
    </SectionPage>
  )
}
