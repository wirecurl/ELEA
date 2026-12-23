import { createFileRoute } from '@tanstack/react-router'

import { Viewer } from '@/components/viewer/viewer'

export const Route = createFileRoute('/_app/people/$personId/$assetId')({
  component: PersonViewer,
})

function PersonViewer() {
  const { personId, assetId } = Route.useParams()
  return <Viewer of={{ view: 'library', scope: 'all', person: personId }} assetId={assetId} />
}
