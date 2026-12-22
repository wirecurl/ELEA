import { createFileRoute } from '@tanstack/react-router'

import { Viewer } from '@/components/viewer/viewer'

export const Route = createFileRoute('/_app/archive/$assetId')({
  component: ArchivedViewer,
})

function ArchivedViewer() {
  const { assetId } = Route.useParams()
  const { scope } = Route.useSearch()
  return <Viewer of={{ view: 'archive', scope: scope ?? 'all' }} assetId={assetId} />
}
