import { createFileRoute } from '@tanstack/react-router'

import { TimelinePage } from '@/components/timeline/timeline-page'
import { FileDropZone } from '@/components/upload/drop-zone'
import { validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/_photos')({
  staticData: { title: m.nav_photos, uploads: true, titleHidden: true },
  validateSearch: validatePhotosSearch,
  component: Photos,
})

function Photos() {
  const { scope } = Route.useSearch()
  return (
    <TimelinePage of={{ view: 'library', scope: scope ?? 'all' }}>
      <FileDropZone />
    </TimelinePage>
  )
}
