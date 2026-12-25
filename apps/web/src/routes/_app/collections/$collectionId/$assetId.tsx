import { createFileRoute } from '@tanstack/react-router'

import { Viewer } from '@/components/viewer/viewer'
import { collectionOf } from '@/lib/collections'

export const Route = createFileRoute('/_app/collections/$collectionId/$assetId')({
  component: CollectionViewer,
})

function CollectionViewer() {
  const { collectionId, assetId } = Route.useParams()
  const { scope } = Route.useSearch()
  const collection = collectionOf(collectionId)
  return collection === undefined ? null : (
    <Viewer of={{ view: 'library', scope: scope ?? 'all', collection }} assetId={assetId} />
  )
}
