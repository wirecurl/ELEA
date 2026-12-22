import { createFileRoute } from '@tanstack/react-router'

import { TimelinePage } from '@/components/timeline/timeline-page'
import { validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/archive')({
  staticData: { title: m.nav_archive },
  validateSearch: validatePhotosSearch,
  component: Archive,
})

function Archive() {
  const { scope } = Route.useSearch()
  return <TimelinePage of={{ view: 'archive', scope: scope ?? 'all' }} />
}
