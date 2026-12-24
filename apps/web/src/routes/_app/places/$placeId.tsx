import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { ChevronLeftIcon, MapPinIcon } from 'lucide-react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { TimelinePage } from '@/components/timeline/timeline-page'
import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { placesQuery } from '@/lib/api/endpoints'
import { formatCity, formatCount, formatPlaceArea } from '@/lib/format'
import { backToPlaces } from '@/lib/places-map'
import { placeIdOf, validatePhotosSearch } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

/** The photos and videos taken at a place, which stay in place under the viewer. */
export const Route = createFileRoute('/_app/places/$placeId')({
  staticData: { title: m.nav_places },
  validateSearch: validatePhotosSearch,
  component: PlacePage,
})

function PlacePage() {
  const { placeId } = Route.useParams()
  const scope = Route.useSearch({ select: (search) => search.scope ?? 'all' })
  const place = placeIdOf(placeId)
  const places = useQuery({ ...placesQuery(scope), enabled: place !== undefined })
  const summary = places.data?.find((entry) => entry.place.id === place)

  return (
    <div className="flex flex-1 flex-col gap-2 pt-1">
      <div className="flex items-center gap-2">
        <Tooltip>
          <TooltipTrigger
            render={
              <Button
                variant="ghost"
                size="icon"
                aria-label={m.place_back()}
                nativeButton={false}
                render={<Link to="/places" search={backToPlaces(scope)} />}
              />
            }
          >
            <ChevronLeftIcon />
          </TooltipTrigger>
          <TooltipContent>{m.place_back()}</TooltipContent>
        </Tooltip>
        {summary && (
          <div className="min-w-0 flex-1">
            <h2 className="truncate text-headline">{formatCity(summary.place)}</h2>
            <p className="truncate text-sm text-muted-foreground">
              {[
                formatPlaceArea(summary.place),
                m.timeline_count({ count: summary.assetCount, shown: formatCount(summary.assetCount) }),
              ].join(' · ')}
            </p>
          </div>
        )}
      </div>
      {place === undefined ? (
        <PagePlaceholder
          icon={MapPinIcon}
          title={m.place_not_found_title()}
          description={m.place_not_found_description()}
        />
      ) : (
        <TimelinePage of={{ view: 'library', scope, place }} />
      )}
    </div>
  )
}
