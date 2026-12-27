import { useQuery } from '@tanstack/react-query'
import {
  ArchiveIcon,
  GalleryVerticalEndIcon,
  HeartIcon,
  ImagesIcon,
  LuggageIcon,
  MapPinIcon,
  UserIcon,
} from 'lucide-react'

import { useRecognition } from '@/components/collections/use-recognition'
import { HeaderActions } from '@/components/header-actions'
import { LibraryFilter } from '@/components/library-filter'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { Skeleton } from '@/components/ui/skeleton'
import { librariesQuery, timelineBucketsQuery } from '@/lib/api/endpoints'
import type { Collection, TimelineScope } from '@/lib/api/schema.gen'
import { showsEverything, type TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import { MemoriesStrip } from './memories-strip'
import type { RevealRequest } from './reveal'
import { TimelineGrid } from './timeline-grid'
import { useMemories } from './use-memories'

/** The user's photos and videos by month, newest or added last first, in one or both libraries, in one of the timeline's views. */
export function Timeline({ of, reveal }: { of: TimelineOf; reveal?: RevealRequest }) {
  const libraries = useQuery(librariesQuery)
  const buckets = useQuery(timelineBucketsQuery(of))
  const memories = useMemories(showsEverything(of) ? of.scope : undefined)
  const failed = libraries.isError ? libraries : buckets.isError ? buckets : undefined

  const sharedLibraryId = libraries.data?.find((library) => library.kind === 'shared')?.id
  // A person belongs to one library.
  const bothLibraries = of.scope === 'all' && of.person === undefined
  let content
  if (failed) {
    content = <LoadError error={failed.error} onRetry={() => void failed.refetch()} />
  } else if (!libraries.isSuccess || !buckets.isSuccess || memories.waiting) {
    content = <TimelineSkeleton />
  } else if (buckets.data.length === 0) {
    content = <EmptyTimeline of={of} />
  } else {
    content = (
      <>
        {memories.data && memories.data.memories.length > 0 && <MemoriesStrip {...memories.data} scope={of.scope} />}
        <TimelineGrid
          key={`${of.scope}:${of.place ?? ''}:${of.person ?? ''}:${of.collection ?? ''}:${of.trip ?? ''}:${of.order ?? ''}`}
          of={of}
          buckets={buckets.data}
          sharedLibraryId={bothLibraries ? sharedLibraryId : undefined}
          reveal={reveal}
        />
      </>
    )
  }
  return (
    <div className="flex flex-1 flex-col">
      {/* A person belongs to one library, so there is nothing to choose. */}
      {of.person === undefined && (
        <HeaderActions>
          <LibraryFilter scope={of.scope} always={showsEverything(of)} />
        </HeaderActions>
      )}
      {content}
    </div>
  )
}

function EmptyTimeline({ of: { view, scope, place, person, collection, trip } }: { of: TimelineOf }) {
  if (person !== undefined) {
    return <PagePlaceholder icon={UserIcon} title={m.person_empty_title()} description={m.person_empty_description()} />
  }
  if (place !== undefined) {
    return <PagePlaceholder icon={MapPinIcon} title={m.place_empty_title()} description={m.place_empty_description()} />
  }
  if (collection !== undefined) return <EmptyCollection collection={collection} scope={scope} />
  if (trip !== undefined) {
    return <PagePlaceholder icon={LuggageIcon} title={m.trip_empty_title()} description={m.trip_empty_description()} />
  }
  if (view === 'favourites') {
    return (
      <PagePlaceholder
        icon={HeartIcon}
        title={m.favourites_empty_title()}
        description={m.favourites_empty_description()}
      />
    )
  }
  if (view === 'archive') {
    return (
      <PagePlaceholder icon={ArchiveIcon} title={m.archive_empty_title()} description={m.archive_empty_description()} />
    )
  }
  const [title, description] = {
    all: [m.photos_empty_title, m.photos_empty_description],
    personal: [m.photos_empty_personal_title, m.photos_empty_personal_description],
    shared: [m.photos_empty_shared_title, m.photos_empty_shared_description],
  }[scope]
  return <PagePlaceholder icon={ImagesIcon} title={title()} description={description()} />
}

/** Says that there is nothing in a collection only once every photo was looked at for it. */
function EmptyCollection({ collection, scope }: { collection: Collection; scope: TimelineScope }) {
  const { pending, unfinished, note } = useRecognition(collection, scope)
  if (pending) return <TimelineSkeleton />
  return (
    <PagePlaceholder
      icon={GalleryVerticalEndIcon}
      title={unfinished ? m.collection_unfinished_title() : m.collection_empty_title()}
      description={note ?? m.collection_empty_description()}
    />
  )
}

function TimelineSkeleton() {
  return (
    <div role="status" aria-label={m.ui_loading()} className="flex flex-col gap-1 pt-10">
      <Skeleton className="mb-5 h-8 w-48" />
      {[0, 1, 2].map((row) => (
        <div key={row} className="flex gap-1">
          {[1.5, 0.75, 1.33, 1.5, 1].map((aspect, index) => (
            <Skeleton key={index} className="h-32 rounded-none md:h-48" style={{ flexGrow: aspect }} />
          ))}
        </div>
      ))}
    </div>
  )
}
