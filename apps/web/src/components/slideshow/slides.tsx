import { useInfiniteQuery, useQueries, useQuery, useQueryClient, type UseQueryResult } from '@tanstack/react-query'
import { type ReactNode, useCallback, useMemo, useState } from 'react'

import type { AssetPages } from '@/components/grid/asset-grid'
import { MediaUrlsContext } from '@/components/media-urls'
import type { TileOpen } from '@/components/timeline/tile'
import { useAlbumOrder } from '@/hooks/use-orders'
import { itemMediaUrls } from '@/lib/albums'
import {
  albumItemsQuery,
  linkAssetsQuery,
  linkMediaUrls,
  memoryAssetsQuery,
  searchQuery,
  timelineBucketsQuery,
  timelineKey,
  timelinePartQuery,
} from '@/lib/api/endpoints'
import type { TimelineAsset } from '@/lib/api/schema.gen'
import { itemTileOf, publicTileOf } from '@/lib/assets'
import type { MemoryOf } from '@/lib/memories'
import type { SearchOf } from '@/lib/search'
import type { Slide } from '@/lib/slideshow'
import { partsOf } from '@/lib/timeline/parts'
import type { TimelineOf } from '@/lib/timeline/views'

/** The places a slideshow can run in; what guests sent and what the user hides is looked through by hand. */
export type SlideshowOf = Exclude<TileOpen, { guests: unknown } | { hidden: unknown }>

/** Which photos and videos of a place to show: all from one on, or only some. */
export interface Shown {
  from?: string
  only?: readonly string[]
}

/** The photos and videos to show, as far as they are loaded. */
export interface Slides {
  slides: readonly Slide[]
  /** Loads those before the first; missing when it is the first. */
  earlier?: () => void
  /** Loads those after the last; missing when it is the last. */
  later?: () => void
  /** Why some could not be loaded, with a way to try again. */
  failed?: { error: unknown; retry: () => void }
  loading: boolean
}

type Render = (slides: Slides) => ReactNode

/** Gives `children` what `shown` names of a place, in its order, from the same queries as its grid. */
export function SlidesOf({ of, shown, children }: { of: SlideshowOf; shown: Shown; children: Render }) {
  if ('timeline' in of) {
    return (
      <TimelineSlides of={of.timeline} shown={shown}>
        {children}
      </TimelineSlides>
    )
  }
  if ('albumId' in of) {
    return (
      <AlbumSlides album={of.albumId} shown={shown}>
        {children}
      </AlbumSlides>
    )
  }
  if ('linkToken' in of) {
    return (
      <LinkSlides token={of.linkToken} shown={shown}>
        {children}
      </LinkSlides>
    )
  }
  if ('memory' in of) {
    return (
      <MemorySlides memory={of.memory} shown={shown}>
        {children}
      </MemorySlides>
    )
  }
  return (
    <SearchSlides search={of.search} shown={shown}>
      {children}
    </SearchSlides>
  )
}

const onlyOf = <A extends Slide>(slides: readonly A[], only: readonly string[] | undefined) => {
  if (only === undefined) return slides
  const wanted = new Set(only)
  return slides.filter((slide) => wanted.has(slide.id))
}

/** The slides of a list that loads in pages from its start. */
function pagedSlides(
  query: AssetPages & Pick<UseQueryResult, 'isError' | 'isPending' | 'error'> & { refetch: () => unknown },
  slides: readonly Slide[],
  only: readonly string[] | undefined,
): Slides {
  const more = only === undefined && query.hasNextPage
  return {
    slides: onlyOf(slides, only),
    later: more ? () => void query.fetchNextPage() : undefined,
    failed: query.isError
      ? { error: query.error, retry: () => void (more ? query.fetchNextPage() : query.refetch()) }
      : undefined,
    loading: query.isPending || query.isFetchingNextPage,
  }
}

function AlbumSlides({ album, shown, children }: { album: string; shown: Shown; children: Render }) {
  const [order] = useAlbumOrder(album)
  const query = useInfiniteQuery(albumItemsQuery(album, order))
  const items = useMemo(() => query.data?.pages.flatMap((page) => page.items) ?? [], [query.data])
  const urls = useMemo(() => itemMediaUrls(album, items), [album, items])
  const slides = useMemo(() => items.map(itemTileOf), [items])
  return <MediaUrlsContext value={urls}>{children(pagedSlides(query, slides, shown.only))}</MediaUrlsContext>
}

function LinkSlides({ token, shown, children }: { token: string; shown: Shown; children: Render }) {
  const query = useInfiniteQuery(linkAssetsQuery(token))
  const urls = useMemo(() => linkMediaUrls(token), [token])
  const slides = useMemo(() => query.data?.pages.flatMap((page) => page.assets.map(publicTileOf)) ?? [], [query.data])
  return <MediaUrlsContext value={urls}>{children(pagedSlides(query, slides, shown.only))}</MediaUrlsContext>
}

function MemorySlides({ memory, shown, children }: { memory: MemoryOf; shown: Shown; children: Render }) {
  const query = useInfiniteQuery(memoryAssetsQuery(memory))
  return children(pagedSlides(query, query.data?.pages.flatMap((page) => page.assets) ?? [], shown.only))
}

function SearchSlides({ search, shown, children }: { search: SearchOf; shown: Shown; children: Render }) {
  const query = useInfiniteQuery(searchQuery(search))
  return children(pagedSlides(query, query.data?.pages.flatMap((page) => page.assets) ?? [], shown.only))
}

/** A timeline, a month or a part of one at a time in both directions from the one it starts in. */
function TimelineSlides({ of, shown, children }: { of: TimelineOf; shown: Shown; children: Render }) {
  const queryClient = useQueryClient()
  const buckets = useQuery(timelineBucketsQuery(of))
  // The grid or the viewer it was started from has loaded the parts with the assets it names.
  const [named] = useState(() => {
    const ids = new Set(shown.only ?? (shown.from === undefined ? [] : [shown.from]))
    return new Set(
      queryClient
        .getQueriesData<TimelineAsset[]>({ queryKey: [...timelineKey(of), 'month'] })
        .filter(([, assets]) => assets?.some((asset) => ids.has(asset.id)))
        .map(([key]) => key.slice(-2).join('/')),
    )
  })
  const [reach, setReach] = useState({ earlier: 0, later: 0 })

  const all = useMemo(() => buckets.data?.flatMap(partsOf) ?? [], [buckets.data])
  const start = Math.max(
    all.findIndex((part) => named.has(part.key)),
    0,
  )
  const [first, last] = [Math.max(start - reach.earlier, 0), start + reach.later]
  const parts = shown.only ? all.filter((part) => named.has(part.key)) : all.slice(first, last + 1)
  const loaded = useQueries({
    queries: parts.map((part) => timelinePartQuery(of, part)),
    combine: useCallback(
      (results: UseQueryResult<TimelineAsset[]>[]) => ({
        assets: results.flatMap((result) => result.data ?? []),
        pending: results.some((result) => result.isPending),
        error: results.find((result) => result.isError)?.error,
      }),
      [],
    ),
  })
  const failed = buckets.isError ? buckets.error : loaded.error

  return children({
    slides: onlyOf(loaded.assets, shown.only),
    earlier:
      shown.only || first === 0 ? undefined : () => setReach((current) => ({ ...current, earlier: start - first + 1 })),
    later:
      shown.only || last >= all.length - 1
        ? undefined
        : () => setReach((current) => ({ ...current, later: last - start + 1 })),
    failed: failed
      ? {
          error: failed,
          retry: () =>
            void queryClient.refetchQueries({
              queryKey: timelineKey(of),
              predicate: (query) => query.state.status === 'error',
            }),
        }
      : undefined,
    loading: buckets.isPending || loaded.pending,
  })
}
