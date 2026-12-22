import { createFileRoute } from '@tanstack/react-router'

import { Viewer } from '@/components/viewer/viewer'

export const Route = createFileRoute('/_app/_photos/photos/$assetId')({
  component: ViewerPage,
})

function ViewerPage() {
  const { assetId } = Route.useParams()
  const { scope } = Route.useSearch()
  return <Viewer of={{ view: 'library', scope: scope ?? 'all' }} assetId={assetId} />
}
