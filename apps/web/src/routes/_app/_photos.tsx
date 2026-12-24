import { createFileRoute } from '@tanstack/react-router'

import { TimelinePage } from '@/components/timeline/timeline-page'
import { FileDropZone } from '@/components/upload/drop-zone'
import { useTimelineOrder } from '@/hooks/use-orders'
import { keepScope } from '@/lib/library-scope'
import { libraryTimeline, validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/_photos')({
  staticData: { title: m.nav_photos, uploads: true, titleHidden: true },
  validateSearch: validatePhotosSearch,
  search: { middlewares: [keepScope] },
  component: Photos,
})

function Photos() {
  const { scope } = Route.useSearch()
  const [order] = useTimelineOrder()
  return (
    <TimelinePage of={libraryTimeline(scope, order)}>
      <FileDropZone />
    </TimelinePage>
  )
}
