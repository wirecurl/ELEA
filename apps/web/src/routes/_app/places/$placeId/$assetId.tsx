import { createFileRoute } from '@tanstack/react-router'

import { Viewer } from '@/components/viewer/viewer'
import { placeIdOf } from '@/lib/timeline/views'

export const Route = createFileRoute('/_app/places/$placeId/$assetId')({
  component: PlaceViewer,
})

function PlaceViewer() {
  const { placeId, assetId } = Route.useParams()
  const { scope } = Route.useSearch()
  const place = placeIdOf(placeId)
  return place === undefined ? null : (
    <Viewer of={{ view: 'library', scope: scope ?? 'all', place }} assetId={assetId} />
  )
}
