import type { AnyRoute, AnyRouter } from '@tanstack/react-router'

import type { TimelineScope } from '@/lib/api/schema.gen'
import { type PhotosSearch, validatePhotosSearch } from '@/lib/timeline/views'

/** What the last address that had a say in it showed, for the pages opened next; never set from anywhere else. */
let last: TimelineScope = 'all'

/** For the routes that follow the choice: a link that names no scope takes the last one; the address leaves out `all`. */
export function keepScope<T extends PhotosSearch>({ search, next }: { search: T; next: (search: T) => T }): T {
  const target = next(search)
  const scope = target.scope ?? last
  return { ...target, scope: scope === 'all' ? undefined : scope }
}

const followsScope = (route: AnyRoute) => route.options.search?.middlewares?.includes(keepScope) ?? false

/** Reads the choice from each address the router goes to; it starts with both libraries. */
export function followScope(router: AnyRouter): void {
  forgetScope()
  router.subscribe('onBeforeNavigate', ({ toLocation }) => {
    const [routes] = router.getMatchedRoutes(toLocation.pathname)
    if (routes.some(followsScope)) {
      last = validatePhotosSearch(toLocation.search).scope ?? 'all'
    }
  })
}

export function forgetScope(): void {
  last = 'all'
}
