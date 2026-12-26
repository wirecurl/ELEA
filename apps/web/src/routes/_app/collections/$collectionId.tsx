import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { ChevronLeftIcon, GalleryVerticalEndIcon } from 'lucide-react'

import { useRecognition } from '@/components/collections/use-recognition'
import { IconLink } from '@/components/icon-button'
import { PagePlaceholder } from '@/components/page-placeholder'
import { PinButton } from '@/components/pins/pin-button'
import { TimelinePage } from '@/components/timeline/timeline-page'
import { timelineBucketsQuery } from '@/lib/api/endpoints'
import { collectionName, collectionOf } from '@/lib/collections'
import { formatCount } from '@/lib/format'
import { keepScope } from '@/lib/library-scope'
import { searchOf, validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** The photos and videos of a collection, which stay in place under the viewer. */
export const Route = createFileRoute('/_app/collections/$collectionId')({
  staticData: { title: m.nav_collections },
  validateSearch: validatePhotosSearch,
  search: { middlewares: [keepScope] },
  component: CollectionPage,
})

function CollectionPage() {
  const { collectionId } = Route.useParams()
  const scope = Route.useSearch({ select: (search) => search.scope ?? 'all' })
  const collection = collectionOf(collectionId)
  const timeline = { view: 'library', scope, collection } as const
  const buckets = useQuery({ ...timelineBucketsQuery(timeline), enabled: collection !== undefined })
  const { note } = useRecognition(collection, scope)
  const count = buckets.data?.reduce((sum, bucket) => sum + bucket.count, 0)

  return (
    <div className="flex flex-1 flex-col gap-2 pt-1">
      <div className="flex items-center gap-2">
        <IconLink label={m.collection_back()} render={<Link to="/collections" search={searchOf(scope)} />}>
          <ChevronLeftIcon />
        </IconLink>
        {collection && (
          <div className="min-w-0 flex-1">
            <h2 className="truncate text-headline">{collectionName(collection)}</h2>
            {count !== undefined && count > 0 && (
              <p className="truncate text-sm text-muted-foreground">
                {m.timeline_count({ count, shown: formatCount(count) })}
              </p>
            )}
          </div>
        )}
        {collection && <PinButton pin={{ kind: 'collection', collection }} />}
      </div>
      {note !== undefined && count !== undefined && count > 0 && (
        <p className="text-sm text-muted-foreground">{note}</p>
      )}
      {collection === undefined ? (
        <PagePlaceholder
          icon={GalleryVerticalEndIcon}
          title={m.collection_not_found_title()}
          description={m.collection_not_found_description()}
        />
      ) : (
        <TimelinePage of={timeline} />
      )}
    </div>
  )
}
