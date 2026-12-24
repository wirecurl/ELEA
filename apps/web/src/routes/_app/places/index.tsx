import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import { MapPinIcon } from 'lucide-react'
import { lazy, Suspense, useEffect, useState } from 'react'

import { LoadError } from '@/components/load-error'
import { PagePlaceholder } from '@/components/page-placeholder'
import { ScopeSwitch } from '@/components/timeline/scope-switch'
import { Skeleton } from '@/components/ui/skeleton'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { librariesQuery, placesQuery, thumbnailUrl } from '@/lib/api/endpoints'
import type { PlaceSummary, TimelineScope } from '@/lib/api/schema.gen'
import { formatCity, formatCount, regionOf } from '@/lib/format'
import { byCountry } from '@/lib/places'
import {
  loadPlacesLayout,
  type MapView,
  type PlacesLayout,
  placesSearchOf,
  rememberMapView,
  savePlacesLayout,
  validatePlacesSearch,
  viewOf,
} from '@/lib/places-map'
import { searchOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/places/')({
  staticData: { title: m.nav_places },
  validateSearch: validatePlacesSearch,
  component: Places,
})

// Leaflet and its styles load with the map, not with the app.
const PlacesMap = lazy(() => import('@/components/places/places-map'))

const LAYOUTS: { value: PlacesLayout; label: () => string }[] = [
  { value: 'map', label: m.places_layout_map },
  { value: 'grid', label: m.places_layout_grid },
]

const isLayout = (value: unknown): value is PlacesLayout => LAYOUTS.some((layout) => layout.value === value)

const GRID = 'grid grid-cols-2 gap-x-4 gap-y-6 sm:grid-cols-3 lg:grid-cols-4 2xl:grid-cols-6'

function Places() {
  const search = Route.useSearch()
  const scope = search.scope ?? 'all'
  const { lat, lng, zoom } = search
  const navigate = useNavigate()
  const libraries = useQuery(librariesQuery)
  const places = useQuery(placesQuery(scope))
  const [layout, setLayout] = useState(loadPlacesLayout)
  const located = places.isSuccess && places.data.length > 0

  useEffect(() => rememberMapView(scope, viewOf({ lat, lng, zoom })), [scope, lat, lng, zoom])

  const chooseLayout = (next: PlacesLayout) => {
    setLayout(next)
    savePlacesLayout(next)
  }
  const moved = (view: MapView) =>
    void navigate({ to: '/places', search: placesSearchOf(scope, view), replace: true, resetScroll: false })
  const open = (summary: PlaceSummary) =>
    void navigate({ to: '/places/$placeId', params: { placeId: String(summary.place.id) }, search: searchOf(scope) })

  let content
  if (places.isError) {
    content = <LoadError error={places.error} onRetry={() => void places.refetch()} />
  } else if (places.isPending) {
    content = (
      <div role="status" aria-label={m.ui_loading()} className={GRID}>
        {[0, 1, 2, 3].map((index) => (
          <Skeleton key={index} className="aspect-square rounded-2xl" />
        ))}
      </div>
    )
  } else if (places.data.length === 0) {
    content = (
      <PagePlaceholder icon={MapPinIcon} title={m.places_empty_title()} description={m.places_empty_description()} />
    )
  } else if (layout === 'map') {
    content = (
      <div className="-mx-4 -mb-12 flex min-h-96 flex-1 sm:mx-0 sm:mb-0 sm:overflow-hidden sm:rounded-2xl">
        <Suspense fallback={<Skeleton role="status" aria-label={m.ui_loading()} className="flex-1 rounded-none" />}>
          <PlacesMap places={places.data} view={viewOf(search)} onViewChange={moved} onOpen={open} />
        </Suspense>
      </div>
    )
  } else {
    content = (
      <>
        {byCountry(places.data).map((country) => (
          <section key={country.code} aria-label={country.name} className="flex flex-col gap-3">
            <h2 className="text-headline">{country.name}</h2>
            <ul className={GRID}>
              {country.places.map((summary) => (
                <PlaceCard key={summary.place.id} summary={summary} scope={scope} />
              ))}
            </ul>
          </section>
        ))}
        <p className="text-xs text-muted-foreground">
          {m.places_attribution()}{' '}
          <a href="https://www.geonames.org/" className="underline underline-offset-2 hover:text-foreground">
            GeoNames
          </a>
          {' · '}
          <a
            href="https://creativecommons.org/licenses/by/4.0/"
            className="underline underline-offset-2 hover:text-foreground"
          >
            CC BY 4.0
          </a>
        </p>
      </>
    )
  }

  const shared = libraries.data?.some((library) => library.kind === 'shared')
  return (
    <div className="flex flex-1 flex-col gap-6 pt-1">
      {(shared || located) && (
        <div className="flex flex-wrap items-center gap-2">
          {shared && (
            <ScopeSwitch scope={scope} onChange={(next) => void navigate({ to: '/places', search: searchOf(next) })} />
          )}
          {located && (
            <ToggleGroup
              aria-label={m.places_layout_label()}
              variant="outline"
              size="sm"
              spacing={0}
              value={[layout]}
              onValueChange={([next]: unknown[]) => {
                // Pressing the chosen one again would leave none chosen; the layout stays.
                if (isLayout(next)) chooseLayout(next)
              }}
              className="ml-auto"
            >
              {LAYOUTS.map(({ value, label }) => (
                <ToggleGroupItem key={value} value={value}>
                  {label()}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
          )}
        </div>
      )}
      {content}
    </div>
  )
}

function PlaceCard({ summary, scope }: { summary: PlaceSummary; scope: TimelineScope }) {
  const { place, assetCount, coverAssetId, coverThumbhash } = summary
  return (
    <li>
      <Link
        to="/places/$placeId"
        params={{ placeId: String(place.id) }}
        search={searchOf(scope)}
        className="flex flex-col gap-2 rounded-2xl outline-none focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
      >
        <span className="flex aspect-square overflow-hidden rounded-2xl bg-muted">
          <img
            src={thumbnailUrl(coverAssetId, coverThumbhash)}
            alt=""
            loading="lazy"
            decoding="async"
            draggable={false}
            className="size-full object-cover"
          />
        </span>
        <span className="flex min-w-0 flex-col px-1">
          <span className="truncate font-medium">{formatCity(place)}</span>
          <span className="truncate text-sm text-muted-foreground">
            {[regionOf(place), m.timeline_count({ count: assetCount, shown: formatCount(assetCount) })]
              .filter(Boolean)
              .join(' · ')}
          </span>
        </span>
      </Link>
    </li>
  )
}
