import { CoverCard } from '@/components/cover-card'
import { Thumbnail } from '@/components/timeline/thumbnail'
import type { TimelineScope, Trip } from '@/lib/api/schema.gen'
import { tripDays, tripName } from '@/lib/trips'

import { useTripActions } from './use-trip-actions'

/** A trip in a list, with what can be done with it. */
export function TripCard({ trip, scope }: { trip: Trip; scope: TimelineScope }) {
  const actions = useTripActions(trip, scope)
  return (
    <>
      <CoverCard
        link={{ to: '/collections/trips/$tripId', params: { tripId: trip.id } }}
        picture={<Thumbnail id={trip.coverAssetId} version={trip.coverThumbhash} lazy />}
        name={tripName(trip)}
        detail={tripDays(trip)}
        groups={[actions.entries]}
      />
      {actions.dialogs}
    </>
  )
}
