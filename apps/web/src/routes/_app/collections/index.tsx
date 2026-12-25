import { useQuery } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { GalleryVerticalEndIcon } from 'lucide-react'

import { COVER_GRID, CoverCard } from '@/components/cover-card'
import { HeaderActions } from '@/components/header-actions'
import { LibraryFilter } from '@/components/library-filter'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { Skeleton } from '@/components/ui/skeleton'
import { collectionsQuery } from '@/lib/api/endpoints'
import { collectionName, inGroups } from '@/lib/collections'
import { formatCount } from '@/lib/format'
import { keepScope } from '@/lib/library-scope'
import { validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/collections/')({
  staticData: { title: m.nav_collections },
  validateSearch: validatePhotosSearch,
  search: { middlewares: [keepScope] },
  component: Collections,
})

function Collections() {
  const scope = Route.useSearch({ select: (search) => search.scope ?? 'all' })
  const collections = useQuery(collectionsQuery(scope))

  let content
  if (collections.isError) {
    content = <LoadError error={collections.error} onRetry={() => void collections.refetch()} />
  } else if (collections.isPending) {
    content = (
      <div role="status" aria-label={m.ui_loading()} className={COVER_GRID}>
        {[0, 1, 2, 3].map((index) => (
          <Skeleton key={index} className="aspect-square rounded-2xl" />
        ))}
      </div>
    )
  } else if (collections.data.length === 0) {
    content = (
      <PagePlaceholder
        icon={GalleryVerticalEndIcon}
        title={m.collections_empty_title()}
        description={m.collections_empty_description()}
      />
    )
  } else {
    content = inGroups(collections.data).map((group) => (
      <section key={group.key} aria-label={group.name} className="flex flex-col gap-3">
        <h2 className="text-headline">{group.name}</h2>
        <ul className={COVER_GRID}>
          {group.collections.map(({ collection, assetCount, coverAssetId, coverThumbhash }) => (
            <CoverCard
              key={collection}
              link={{ to: '/collections/$collectionId', params: { collectionId: collection } }}
              cover={coverAssetId}
              thumbhash={coverThumbhash}
              name={collectionName(collection)}
              detail={m.timeline_count({ count: assetCount, shown: formatCount(assetCount) })}
            />
          ))}
        </ul>
      </section>
    ))
  }

  return (
    <div className="flex flex-1 flex-col gap-6 pt-1">
      <HeaderActions>
        <LibraryFilter scope={scope} />
      </HeaderActions>
      {content}
    </div>
  )
}
