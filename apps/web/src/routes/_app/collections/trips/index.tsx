import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { ChevronLeftIcon, EyeIcon, LuggageIcon } from 'lucide-react'
import { useState } from 'react'

import { COVER_GRID } from '@/components/cover-card'
import { HeaderActions } from '@/components/header-actions'
import { IconButton, IconLink } from '@/components/icon-button'
import { LibraryFilter } from '@/components/library-filter'
import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { TripCard } from '@/components/trips/trip-card'
import { Skeleton } from '@/components/ui/skeleton'
import { tripsQuery } from '@/lib/api/endpoints'
import type { TimelineScope, Trip } from '@/lib/api/schema.gen'
import { keepScope } from '@/lib/library-scope'
import { searchOf, validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/collections/trips/')({
  staticData: { title: m.nav_collections },
  validateSearch: validatePhotosSearch,
  search: { middlewares: [keepScope] },
  component: Trips,
})

function Trips() {
  const scope = Route.useSearch({ select: (search) => search.scope ?? 'all' })
  const trips = useQuery(tripsQuery(scope))
  const [showHidden, setShowHidden] = useState(false)
  const shown = trips.data?.filter((trip) => !trip.hidden) ?? []
  const hidden = trips.data?.filter((trip) => trip.hidden) ?? []

  let content
  if (trips.isError) {
    content = <LoadError error={trips.error} onRetry={() => void trips.refetch()} />
  } else if (trips.isPending) {
    content = (
      <div role="status" aria-label={m.ui_loading()} className={COVER_GRID}>
        {[0, 1, 2, 3].map((index) => (
          <Skeleton key={index} className="aspect-square rounded-2xl" />
        ))}
      </div>
    )
  } else if (trips.data.length === 0) {
    content = (
      <PagePlaceholder icon={LuggageIcon} title={m.trips_empty_title()} description={m.trips_empty_description()} />
    )
  } else {
    content = (
      <>
        {shown.length > 0 && <TripGrid trips={shown} scope={scope} />}
        {shown.length === 0 && !showHidden && <p className="text-sm text-muted-foreground">{m.trips_all_hidden()}</p>}
        {showHidden && hidden.length > 0 && (
          <section aria-label={m.trips_hidden()} className="flex flex-col gap-3">
            <h3 className="text-headline">{m.trips_hidden()}</h3>
            <TripGrid trips={hidden} scope={scope} />
          </section>
        )}
      </>
    )
  }

  return (
    <div className="flex flex-1 flex-col gap-6 pt-1">
      <HeaderActions>
        <LibraryFilter scope={scope} />
        {hidden.length > 0 && (
          <IconButton
            label={m.trips_show_hidden()}
            aria-pressed={showHidden}
            className="aria-pressed:bg-muted"
            onClick={() => setShowHidden((shown) => !shown)}
          >
            <EyeIcon />
          </IconButton>
        )}
      </HeaderActions>
      <div className="flex items-center gap-2">
        <IconLink label={m.collection_back()} render={<Link to="/collections" search={searchOf(scope)} />}>
          <ChevronLeftIcon />
        </IconLink>
        <h2 className="truncate text-headline">{m.trips()}</h2>
      </div>
      {content}
    </div>
  )
}

function TripGrid({ trips, scope }: { trips: readonly Trip[]; scope: TimelineScope }) {
  return (
    <ul className={COVER_GRID}>
      {trips.map((trip) => (
        <TripCard key={trip.id} trip={trip} scope={scope} />
      ))}
    </ul>
  )
}
