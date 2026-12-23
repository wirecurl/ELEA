import { useInfiniteQuery, useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute, Link, Outlet } from '@tanstack/react-router'
import { HourglassIcon, InfoIcon, SearchIcon, SearchSlashIcon, SearchXIcon } from 'lucide-react'
import { useMemo, useState } from 'react'

import { TimelineAssetGrid } from '@/components/grid/timeline-asset-grid'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { foundNote } from '@/components/search/found-text'
import { SearchFilters } from '@/components/search/search-filters'
import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { isApiError } from '@/lib/api/client'
import { meQuery, searchQuery } from '@/lib/api/endpoints'
import type { PictureSearch } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { type SearchOf, timelineOfSearch, validateSearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'

/** The photos and videos that say or show what was searched for, the best match first. They stay in place under the viewer. */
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

/** Why only the text of the photos was searched. */
const WITHOUT_PICTURES: Record<Exclude<PictureSearch, 'searched'>, () => string> = {
  disabled: m.search_only_text_disabled,
  notReady: m.search_only_text_not_ready,
  unavailable: m.search_only_text_unavailable,
}

function Results({ search, reveal }: { search: SearchOf; reveal?: RevealRequest }) {
  const { data: me } = useSuspenseQuery(meQuery)
  const results = useInfiniteQuery(searchQuery(search))
  const pages = results.data?.pages
  const notes = useMemo(
    () => new Map(pages?.flatMap(({ texts = [] }) => texts.map((text) => [text.assetId, foundNote(text)] as const))),
    [pages],
  )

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
  const last = results.data.pages.at(-1)
  const total = last?.total ?? 0
  const pictures = last?.pictures ?? 'searched'
  if (assets.length === 0) {
    return (
      <PagePlaceholder icon={SearchXIcon} title={m.search_empty_title()} description={m.search_empty_description()} />
    )
  }
  return (
    <>
      <p className="text-sm text-muted-foreground">{m.timeline_count({ count: total, shown: formatCount(total) })}</p>
      {pictures !== 'searched' && (
        <p className="flex items-center gap-1.5 text-sm text-muted-foreground">
          <InfoIcon aria-hidden className="size-4 shrink-0" />
          {WITHOUT_PICTURES[pictures]()}
        </p>
      )}
      <TimelineAssetGrid
        assets={assets}
        pages={results}
        open={{ search }}
        timeline={timelineOfSearch(search)}
        note={({ id }) => notes.get(id)}
        reveal={reveal}
      />
    </>
  )
}
