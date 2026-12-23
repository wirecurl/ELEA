import { createFileRoute } from '@tanstack/react-router'

import { Viewer } from '@/components/viewer/viewer'
import { useTimelineOrder } from '@/hooks/use-orders'
import { libraryTimeline } from '@/lib/timeline/views'

export const Route = createFileRoute('/_app/_photos/photos/$assetId')({
  component: ViewerPage,
})

function ViewerPage() {
  const { assetId } = Route.useParams()
  const { scope } = Route.useSearch()
  const [order] = useTimelineOrder()
  return <Viewer of={libraryTimeline(scope, order)} assetId={assetId} />
}
