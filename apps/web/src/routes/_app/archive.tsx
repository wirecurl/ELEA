import { createFileRoute } from '@tanstack/react-router'

import { TimelinePage } from '@/components/timeline/timeline-page'
import { keepScope } from '@/lib/library-scope'
import { validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/archive')({
  staticData: { title: m.nav_archive },
  validateSearch: validatePhotosSearch,
  search: { middlewares: [keepScope] },
  component: Archive,
})

function Archive() {
  const { scope } = Route.useSearch()
  return <TimelinePage of={{ view: 'archive', scope: scope ?? 'all' }} />
}
