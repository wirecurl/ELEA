import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { createFileRoute, Link, Outlet } from '@tanstack/react-router'
import { ChevronLeftIcon, HistoryIcon, PlayIcon } from 'lucide-react'
import { useState } from 'react'

import { TimelineAssetGrid } from '@/components/grid/timeline-asset-grid'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { useSlideshow } from '@/components/slideshow/use-slideshow'
import { RevealContext, type RevealRequest } from '@/components/timeline/reveal'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { memoriesQuery, memoryAssetsQuery } from '@/lib/api/endpoints'
import { formatCount, formatDayRange } from '@/lib/format'
import { type MemoryOf, memoryOf, yearsAgo } from '@/lib/memories'
import { searchOf, validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** The photos and videos taken on a day in an earlier year, which stay in place under the viewer. */
export const Route = createFileRoute('/_app/memories/$date/$year')({
  staticData: { title: m.nav_memories },
  validateSearch: validatePhotosSearch,
  component: MemoryPage,
})

function MemoryPage() {
  const { date, year } = Route.useParams()
  const scope = Route.useSearch({ select: (search) => search.scope ?? 'all' })
  const [reveal, setReveal] = useState<RevealRequest>()
  const memory = memoryOf(date, year, scope)

  return (
    <RevealContext value={setReveal}>
      <div className="flex flex-1 flex-col gap-4 pt-1">
        <div className="flex items-center gap-2">
          <Tooltip>
            <TooltipTrigger
              render={
                <Button
                  variant="ghost"
                  size="icon"
                  aria-label={m.memory_back()}
                  nativeButton={false}
                  render={<Link to="/" search={searchOf(scope)} />}
                />
              }
            >
              <ChevronLeftIcon />
            </TooltipTrigger>
            <TooltipContent>{m.memory_back()}</TooltipContent>
          </Tooltip>
          {memory && <MemoryHeading memory={memory} />}
        </div>
        {memory ? (
          <MemoryAssets memory={memory} reveal={reveal} />
        ) : (
          <PagePlaceholder
            icon={HistoryIcon}
            title={m.memory_not_found_title()}
            description={m.memory_not_found_description()}
          />
        )}
      </div>
      <Outlet />
    </RevealContext>
  )
}

function MemoryHeading({ memory }: { memory: MemoryOf }) {
  const { date, year, scope } = memory
  const slideshow = useSlideshow({ memory })
  const { data } = useQuery(memoriesQuery(scope, date))
  const summary = data?.memories.find((entry) => entry.year === year)
  return (
    <>
      <div className="min-w-0 flex-1">
        <h2 className="truncate text-headline">{yearsAgo(date, year)}</h2>
        {/* As high as its line before the memory is known, so the photos stay where they are. */}
        <p className="h-5 truncate text-sm text-muted-foreground">
          {summary &&
            [
              formatDayRange(summary.firstDay, summary.lastDay),
              m.timeline_count({ count: summary.count, shown: formatCount(summary.count) }),
            ].join(' · ')}
        </p>
      </div>
      {summary && (
        <Button variant="outline" onClick={() => slideshow.start()}>
          <PlayIcon data-icon="inline-start" />
          <span className="max-sm:sr-only">{m.slideshow()}</span>
        </Button>
      )}
      {slideshow.dialog}
    </>
  )
}

function MemoryAssets({ memory, reveal }: { memory: MemoryOf; reveal?: RevealRequest }) {
  const query = useInfiniteQuery(memoryAssetsQuery(memory))
  if (query.isError) return <LoadError error={query.error} onRetry={() => void query.refetch()} />
  if (!query.data) return <Skeleton role="status" aria-label={m.ui_loading()} className="h-48" />
  const assets = query.data.pages.flatMap((page) => page.assets)
  if (assets.length === 0) {
    return (
      <PagePlaceholder icon={HistoryIcon} title={m.memory_empty_title()} description={m.memory_empty_description()} />
    )
  }
  return (
    <TimelineAssetGrid
      assets={assets}
      pages={query}
      open={{ memory }}
      timeline={{ view: 'library', scope: memory.scope }}
      reveal={reveal}
    />
  )
}
