import { createFileRoute } from '@tanstack/react-router'

import { TimelinePage } from '@/components/timeline/timeline-page'
import { keepScope } from '@/lib/library-scope'
import { validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/favourites')({
  staticData: { title: m.nav_favourites },
  validateSearch: validatePhotosSearch,
  search: { middlewares: [keepScope] },
  component: Favourites,
})

function Favourites() {
  const { scope } = Route.useSearch()
  return <TimelinePage of={{ view: 'favourites', scope: scope ?? 'all' }} />
}
