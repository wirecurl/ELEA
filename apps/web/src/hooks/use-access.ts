import { useQuery } from '@tanstack/react-query'

import { librariesQuery, meQuery } from '@/lib/api/endpoints'
import type { Viewer } from '@/lib/permissions'

/** The user with the libraries they see; undefined while those load. */
export function useAccess(): Viewer | undefined {
  const me = useQuery(meQuery).data
  const libraries = useQuery(librariesQuery).data
  if (!me || !libraries) return undefined
  return {
    userId: me.id,
    personalLibraryId: me.personalLibraryId,
    sharedLibraryId: libraries.find((library) => library.kind === 'shared')?.id,
  }
}
