import { createFileRoute } from '@tanstack/react-router'

import { Viewer } from '@/components/viewer/viewer'

export const Route = createFileRoute('/_app/collections/trips/$tripId/$assetId')({
  component: TripViewer,
})

function TripViewer() {
  const { tripId, assetId } = Route.useParams()
  const { scope } = Route.useSearch()
  return <Viewer of={{ view: 'library', scope: scope ?? 'all', trip: tripId }} assetId={assetId} />
}
