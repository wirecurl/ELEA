import { createFileRoute } from '@tanstack/react-router'

import { Viewer } from '@/components/viewer/viewer'

export const Route = createFileRoute('/_app/favourites/$assetId')({
  component: FavouriteViewer,
})

function FavouriteViewer() {
  const { assetId } = Route.useParams()
  const { scope } = Route.useSearch()
  return <Viewer view="favourites" assetId={assetId} scope={scope ?? 'all'} />
}
