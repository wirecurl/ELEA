import { useInfiniteQuery, useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute, Link, Outlet, useNavigate } from '@tanstack/react-router'
import { HourglassIcon, SearchIcon, SearchSlashIcon, SearchXIcon } from 'lucide-react'
import { useCallback, useState } from 'react'

import { AssetGrid } from '@/components/grid/asset-grid'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { SearchFilters } from '@/components/search/search-filters'
import { AssetMenu } from '@/components/selection/asset-menu'
import { GridSelectionBar } from '@/components/selection/grid-selection-bar'
import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { tileLink } from '@/components/timeline/tile-link'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { isApiError } from '@/lib/api/client'
import { meQuery, searchQuery } from '@/lib/api/endpoints'
import { formatCount } from '@/lib/format'
import { type SearchOf, timelineOfSearch, validateSearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'

/** The photos and videos that show what was searched for, the best match first. They stay in place under the viewer. */
export const Route = createFileRoute('/_app/search')({
  staticData: { title: m.nav_search },
  validateSearch: validateSearchOf,
  component: SearchPage,
})

function SearchPage() {
  const search = Route.useSearch()
  const [reveal, setReveal] = useState<RevealRequest>()
  return (
    <RevealContext value={setReveal}>
      <div className="flex flex-1 flex-col gap-3 pt-1">
        <SearchFilters search={search} />
        {search.q === undefined ? (
          <PagePlaceholder
            icon={SearchIcon}
            title={m.search_start_title()}
            description={m.search_start_description()}
          />
        ) : (
          <Results search={search} reveal={reveal} />
        )}
      </div>
      <Outlet />
    </RevealContext>
  )
}

function Results({ search, reveal }: { search: SearchOf; reveal?: RevealRequest }) {
  const { data: me } = useSuspenseQuery(meQuery)
  const navigate = useNavigate()
  const results = useInfiniteQuery(searchQuery(search))
  const { isFetchingNextPage, fetchNextPage } = results
  const more = useCallback(() => {
    if (!isFetchingNextPage) void fetchNextPage()
  }, [isFetchingNextPage, fetchNextPage])

  if (results.isError) {
    if (isApiError(results.error, 'search_disabled')) {
      return (
        <PagePlaceholder
          icon={SearchSlashIcon}
          title={m.search_disabled_title()}
          description={m.search_disabled_description()}
          action={
            me.isAdmin && (
              <Button variant="outline" nativeButton={false} render={<Link to="/admin/smart-search" />}>
                {m.search_open_settings()}
              </Button>
            )
          }
        />
      )
    }
    if (isApiError(results.error, 'search_not_ready')) {
      return (
        <PagePlaceholder
          icon={HourglassIcon}
          title={m.search_not_ready_title()}
          description={m.search_not_ready_description()}
          action={
            <Button variant="outline" onClick={() => void results.refetch()}>
              {m.error_retry()}
            </Button>
          }
        />
      )
    }
    return <LoadError error={results.error} onRetry={() => void results.refetch()} />
  }
  if (!results.data) return <Skeleton role="status" aria-label={m.ui_loading()} className="h-48" />

  const assets = results.data.pages.flatMap((page) => page.assets)
  const total = results.data.pages.at(-1)?.total ?? 0
  if (assets.length === 0) {
    return (
      <PagePlaceholder icon={SearchXIcon} title={m.search_empty_title()} description={m.search_empty_description()} />
    )
  }
  const byId = new Map(assets.map((asset) => [asset.id, asset]))
  const actionAssets = (ids: readonly string[]) =>
    ids.flatMap((id) => {
      const asset = byId.get(id)
      return asset ? [{ ...asset, archived: search.archived ?? false }] : []
    })
  const open = { search }
  return (
    <>
      <p className="text-sm text-muted-foreground">{m.timeline_count({ count: total, shown: formatCount(total) })}</p>
      <AssetGrid
        assets={assets}
        open={open}
        hasMore={results.hasNextPage}
        onMore={more}
        reveal={reveal}
        selectionBar={(ids, clear) => (
          <GridSelectionBar assets={actionAssets(ids)} stacks={timelineOfSearch(search)} onClear={clear} />
        )}
        draggable
        menu={(target, clear) => (
          <AssetMenu
            target={target}
            assets={actionAssets(target.ids)}
            stacks={timelineOfSearch(search)}
            onOpen={() => void navigate(tileLink(open, target.id))}
            onClear={clear}
          />
        )}
      />
    </>
  )
}
