import { Link } from '@tanstack/react-router'
import { cn } from 'cn'

import { ScrollArea, ScrollBar } from '@/components/ui/scroll-area'
import type { Memory, TimelineScope } from '@/lib/api/schema.gen'
import { formatCount, formatDayRange } from '@/lib/format'
import { yearsAgo } from '@/lib/memories'
import { thumbhashUrl } from '@/lib/thumbhash'
import { searchOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import { Thumbnail } from './thumbnail'

/** The memories of a day as a row of cards above the timeline, which scrolls sideways. */
export function MemoriesStrip({
  date,
  memories,
  scope,
}: {
  date: string
  memories: readonly Memory[]
  scope: TimelineScope
}) {
  return (
    // Contained, or the row of cards would make the page as wide as itself.
    <section aria-label={m.nav_memories()} className="-mx-4 contain-inline-size md:-mx-6">
      <ScrollArea>
        <ul className="flex w-max gap-2 px-4 pt-1.5 pb-3 md:px-6">
          {memories.map((memory) => (
            <li key={memory.year}>
              <MemoryCard date={date} memory={memory} scope={scope} />
            </li>
          ))}
        </ul>
        <ScrollBar
          orientation="horizontal"
          className="mx-4 opacity-0 transition-opacity data-hovering:opacity-100 data-scrolling:opacity-100 md:mx-6"
        />
      </ScrollArea>
    </section>
  )
}

function MemoryCard({ date, memory, scope }: { date: string; memory: Memory; scope: TimelineScope }) {
  const { year, count, firstDay, lastDay, cover } = memory
  const ago = yearsAgo(date, year)
  const days = formatDayRange(firstDay, lastDay)
  return (
    <Link
      to="/memories/$date/$year"
      params={{ date, year: String(year) }}
      search={searchOf(scope)}
      aria-label={[ago, days, m.timeline_count({ count, shown: formatCount(count) })].join(', ')}
      draggable={false}
      onFocus={({ currentTarget: card }) => {
        // Browsers leave a card where it is as long as a part of it shows.
        if (card.matches(':focus-visible')) card.scrollIntoView({ block: 'nearest', inline: 'nearest' })
      }}
      className="relative grid h-32 w-52 scroll-mx-4 grid-cols-3 grid-rows-2 gap-0.5 overflow-hidden rounded-2xl outline-none select-none focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background md:h-36 md:w-60 md:scroll-mx-6"
    >
      {cover.map((asset, index) => (
        <span
          key={asset.id}
          className={cn(
            'overflow-hidden bg-muted bg-cover bg-center',
            index === 0 && (cover.length === 1 ? 'col-span-3 row-span-2' : 'col-span-2 row-span-2'),
            cover.length === 2 && index === 1 && 'row-span-2',
          )}
          style={{ backgroundImage: asset.thumbhash ? `url(${thumbhashUrl(asset.thumbhash)})` : undefined }}
        >
          <Thumbnail key={asset.thumbhash} id={asset.id} version={asset.thumbhash} lazy />
        </span>
      ))}
      <span className="absolute inset-x-0 bottom-0 flex flex-col bg-linear-to-t from-scrim to-transparent px-3 pt-8 pb-2 text-scrim-foreground">
        <span className="truncate text-sm font-semibold">{ago}</span>
        <span className="truncate text-xs">{days}</span>
      </span>
    </Link>
  )
}
