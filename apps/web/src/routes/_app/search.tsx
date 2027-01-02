import { useInfiniteQuery, useQuery, useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute, Link, Outlet, useNavigate } from '@tanstack/react-router'
import { HourglassIcon, InfoIcon, SearchIcon, SearchSlashIcon, SearchXIcon } from 'lucide-react'
import { useMemo, useState } from 'react'

import { TimelineAssetGrid } from '@/components/grid/timeline-asset-grid'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { foundNote } from '@/components/search/found-text'
import { SearchFilters } from '@/components/search/search-filters'
import { unreadNote, unreadNoteOfMany } from '@/components/search/unread'
import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { isApiError } from '@/lib/api/client'
import { meQuery, searchProgressQuery, searchQuery } from '@/lib/api/endpoints'
import type { PictureSearch } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { isFiltered, isNarrowed, type SearchOf, timelineOfSearch, validateSearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'

/**
 * The photos and videos that say or show what was searched for, the best match first, or all that pass the filters. They
 * stay in place under the viewer.
 */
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
        {search.q === undefined && !isNarrowed(search) ? (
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

/** How soon to look again when more was read. */
const RETRY_INTERVAL = 5_000

/** Why only the text of the photos was searched. */
const WITHOUT_PICTURES: Record<Exclude<PictureSearch, 'searched'>, () => string> = {
  disabled: m.search_only_text_disabled,
  notReady: m.search_only_text_not_ready,
  unavailable: m.search_only_text_unavailable,
}

function Results({ search, reveal }: { search: SearchOf; reveal?: RevealRequest }) {
  const navigate = useNavigate()
  const { data: me } = useSuspenseQuery(meQuery)
  // Filters alone find what has not been looked at as well.
  const progress = useQuery({ ...searchProgressQuery(search.scope ?? 'all'), enabled: search.q !== undefined })
  const results = useInfiniteQuery({
    ...searchQuery(search),
    // While nothing is found, what was read since may be it; results on screen stay as they are.
    refetchInterval: ({ state }) =>
      state.data?.pages[0]?.total === 0 && state.dataUpdatedAt < progress.dataUpdatedAt ? RETRY_INTERVAL : false,
  })
  const pages = results.data?.pages
  const found = useMemo(
    () => new Map(pages?.flatMap(({ texts = [] }) => texts.map((text) => [text.assetId, foundNote(text)] as const))),
    [pages],
  )

  const { pictures: unseen, texts: unread } = (search.q !== undefined && progress.data) || {}
  if (results.isError) {
    const textNote = unreadNote({ texts: unread })
    const alsoUnread = (description: string) => [description, textNote].filter(Boolean).join(' ')
    if (isApiError(results.error, 'search_disabled')) {
      return (
        <PagePlaceholder
          icon={SearchSlashIcon}
          title={m.search_disabled_title()}
          description={alsoUnread(m.search_disabled_description())}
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
          description={alsoUnread(m.search_not_ready_description())}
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
  // Without pictures, the reason is said instead.
  const unfinished = { pictures: pictures === 'searched' ? unseen : undefined, texts: unread }
  if (assets.length === 0) {
    const note = unreadNote(unfinished)
    return note === undefined ? (
      <PagePlaceholder
        icon={SearchXIcon}
        title={m.search_empty_title()}
        description={m.search_empty_description()}
        action={
          isFiltered(search) && (
            <Button
              variant="outline"
              onClick={() =>
                void navigate({ to: '/search', search: search.q === undefined ? {} : { q: search.q }, replace: true })
              }
            >
              {m.search_clear_filters()}
            </Button>
          )
        }
      />
    ) : (
      <PagePlaceholder icon={HourglassIcon} title={m.search_unread_title()} description={note} />
    )
  }
  const notes = [
    pictures === 'searched' ? undefined : WITHOUT_PICTURES[pictures](),
    unreadNoteOfMany(unfinished),
  ].filter((note) => note !== undefined)
  return (
    <>
      <p className="text-sm text-muted-foreground">{m.timeline_count({ count: total, shown: formatCount(total) })}</p>
      {notes.length > 0 && (
        <p className="flex items-start gap-1.5 text-sm text-muted-foreground">
          <InfoIcon aria-hidden className="mt-0.5 size-4 shrink-0" />
          {notes.join(' ')}
        </p>
      )}
      <TimelineAssetGrid
        assets={assets}
        pages={results}
        open={{ search }}
        timeline={timelineOfSearch(search)}
        note={({ id }) => found.get(id)}
        reveal={reveal}
      />
    </>
  )
}
