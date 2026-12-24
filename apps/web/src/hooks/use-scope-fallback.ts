import { useQuery } from '@tanstack/react-query'
import { useNavigate, useSearch } from '@tanstack/react-router'
import { useEffect } from 'react'

import { librariesQuery } from '@/lib/api/endpoints'
import { forgetScope } from '@/lib/library-scope'

/** Shows everything again once there is no shared library, such as after leaving it or from an old bookmark. */
export function useScopeFallback(): void {
  const navigate = useNavigate()
  const libraries = useQuery(librariesQuery)
  const alone = libraries.isSuccess && !libraries.data.some((library) => library.kind === 'shared')
  const scope = useSearch({ strict: false, select: (search) => search.scope })
  useEffect(() => {
    if (!alone) return
    forgetScope()
    if (scope === undefined) return
    void navigate({
      to: '.',
      search: (search) => ({ ...search, scope: undefined }),
      state: true,
      replace: true,
      resetScroll: false,
    })
  }, [alone, scope, navigate])
}
