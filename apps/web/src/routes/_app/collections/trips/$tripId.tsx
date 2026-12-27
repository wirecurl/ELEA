import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { ChevronLeftIcon, LuggageIcon } from 'lucide-react'

import { EntryContextMenu, EntryMenu } from '@/components/entry-menus'
import { IconLink } from '@/components/icon-button'
import { PagePlaceholder } from '@/components/page-placeholder'
import { TimelinePage } from '@/components/timeline/timeline-page'
import { useTripActions } from '@/components/trips/use-trip-actions'
import { timelineBucketsQuery, tripsQuery } from '@/lib/api/endpoints'
import type { TimelineScope, Trip } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { keepScope } from '@/lib/library-scope'
import { searchOf, validatePhotosSearch } from '@/lib/timeline/views'
import { tripDays, tripIdOf, tripName } from '@/lib/trips'
import { m } from '@/paraglide/messages'

/** The photos and videos of a trip, which stay in place under the viewer. */
export const Route = createFileRoute('/_app/collections/trips/$tripId')({
  staticData: { title: m.nav_collections },
  validateSearch: validatePhotosSearch,
  search: { middlewares: [keepScope] },
  component: TripPage,
})

function TripPage() {
  const { tripId } = Route.useParams()
  const scope = Route.useSearch({ select: (search) => search.scope ?? 'all' })
  const id = tripIdOf(tripId)
  const trips = useQuery({ ...tripsQuery(scope), enabled: id !== undefined })
  const trip = trips.data?.find((other) => other.id === id)
  // One library alone may hold nothing of a trip there is.
  const isGone = id === undefined || (scope === 'all' && trips.isSuccess && !trip)

  return (
    <div className="flex flex-1 flex-col gap-2 pt-1">
      <div className="flex items-center gap-2">
        <IconLink label={m.trips_back()} render={<Link to="/collections/trips" search={searchOf(scope)} />}>
          <ChevronLeftIcon />
        </IconLink>
        {trip && <TripHeader key={trip.id} trip={trip} scope={scope} />}
      </div>
      {isGone ? (
        <PagePlaceholder
          icon={LuggageIcon}
          title={m.trip_not_found_title()}
          description={m.trip_not_found_description()}
        />
      ) : (
        <TimelinePage of={{ view: 'library', scope, trip: id }} />
      )}
    </div>
  )
}

function TripHeader({ trip, scope }: { trip: Trip; scope: TimelineScope }) {
  const actions = useTripActions(trip, scope)
  const buckets = useQuery(timelineBucketsQuery({ view: 'library', scope, trip: trip.id }))
  const count = buckets.data?.reduce((sum, bucket) => sum + bucket.count, 0)
  const name = tripName(trip)
  const groups = [actions.entries]
  return (
    <EntryContextMenu groups={groups} render={<div className="flex min-w-0 flex-1 items-center gap-2" />}>
      <div className="min-w-0 flex-1">
        <h2 title={name} className="truncate text-headline">
          {name}
        </h2>
        <p className="truncate text-sm text-muted-foreground">
          {[
            tripDays(trip),
            count !== undefined && m.timeline_count({ count, shown: formatCount(count) }),
            trip.hidden && m.trip_is_hidden(),
          ]
            .filter(Boolean)
            .join(' · ')}
        </p>
      </div>
      <EntryMenu label={m.trip_actions({ name })} groups={groups} />
      {actions.dialogs}
    </EntryContextMenu>
  )
}
