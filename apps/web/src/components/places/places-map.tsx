import 'leaflet/dist/leaflet.css'

import L from 'leaflet'
import { MinusIcon, PlusIcon } from 'lucide-react'
import { useEffect, useEffectEvent, useRef, useState } from 'react'
import { createPortal } from 'react-dom'

import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { thumbnailUrl } from '@/lib/api/endpoints'
import type { PlaceSummary } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { type Cluster, clusterPlaces, MAX_ZOOM, type MapView, MIN_ZOOM } from '@/lib/places-map'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

/** The side of a marker in pixels; markers closer than `SPACING` share one. */
const PIN = 56
const SPACING = 64
/** A single place is shown about as wide as a city. */
const FITTED_ZOOM = 12
const TILES = '/api/map/tiles/{z}/{x}/{y}'

interface Pin {
  key: string
  cluster: Cluster
  latLng: L.LatLng
  element: HTMLElement
}

interface Props {
  places: readonly PlaceSummary[]
  /** Where the map looks; without one it fits all places. */
  view: MapView | undefined
  onViewChange: (view: MapView) => void
  onOpen: (place: PlaceSummary) => void
}

/** The places on OpenStreetMap; places whose markers would overlap share one, which zooms in until they part. */
export default function PlacesMap({ places, view, onViewChange, onOpen }: Props) {
  const container = useRef<HTMLDivElement>(null)
  const [map, setMap] = useState<L.Map>()
  const [pins, setPins] = useState<Pin[]>([])
  const [zoom, setZoom] = useState(MIN_ZOOM)
  // Set once a place opens: a pan still under way must not move the address back here.
  const leaving = useRef(false)

  const placePins = useEffectEvent((map: L.Map, layer: L.LayerGroup) => {
    // A marker about to go may hold the focus; the map keeps it instead of the page.
    if (pins.some((pin) => pin.element.contains(document.activeElement))) map.getContainer().focus()
    layer.clearLayers()
    const next: Pin[] = []
    for (const cluster of clusterPlaces(places, map.getZoom(), SPACING)) {
      const lead = cluster.places[0]
      if (!lead) continue
      const latLng = L.latLng(lead.place.latitude, lead.place.longitude)
      const icon = L.divIcon({ className: '', iconSize: [PIN, PIN] })
      const marker = L.marker(latLng, { icon, keyboard: false, riseOnHover: true }).addTo(layer)
      const element = marker.getElement()
      if (element) next.push({ key: `${lead.place.id}:${cluster.places.length}`, cluster, latLng, element })
    }
    setPins(next)
    setZoom(map.getZoom())
  })

  const fit = useEffectEvent((map: L.Map) => {
    if (view) return
    const bounds = L.latLngBounds(places.map(({ place }) => [place.latitude, place.longitude]))
    if (bounds.isValid()) map.fitBounds(bounds, { padding: [PIN, PIN], maxZoom: FITTED_ZOOM, animate: false })
    else map.setView([20, 0], MIN_ZOOM)
  })

  const start = useEffectEvent((map: L.Map) => {
    if (view) map.setView([view.lat, view.lng], view.zoom, { animate: false })
  })

  const reportView = useEffectEvent((map: L.Map) => {
    if (leaving.current) return
    const center = map.getCenter().wrap()
    onViewChange({ lat: center.lat, lng: center.lng, zoom: map.getZoom() })
  })

  useEffect(() => {
    if (!container.current) return
    const motion = moves()
    const created = L.map(container.current, {
      zoomControl: false,
      attributionControl: false,
      minZoom: MIN_ZOOM,
      maxZoom: MAX_ZOOM,
      worldCopyJump: true,
      zoomAnimation: motion,
      fadeAnimation: motion,
      markerZoomAnimation: motion,
      inertia: motion,
    })
    start(created)
    L.tileLayer(TILES, { minZoom: MIN_ZOOM, maxZoom: MAX_ZOOM }).addTo(created)
    created.getContainer().setAttribute('aria-label', m.places_map_label())
    created.getContainer().setAttribute('role', 'region')
    created.on('moveend', () => reportView(created))
    setMap(created)
    return () => {
      created.remove()
      setMap(undefined)
      setPins([])
    }
  }, [])

  useEffect(() => {
    if (!map) return
    fit(map)
    const layer = L.layerGroup().addTo(map)
    const repin = () => placePins(map, layer)
    repin()
    map.on('zoomend', repin)
    return () => {
      map.off('zoomend', repin)
      layer.remove()
    }
  }, [map, places])

  const choose = (cluster: Cluster) => {
    const lead = cluster.places[0]
    if (!map || !lead) return
    if (cluster.places.length === 1 || map.getZoom() >= MAX_ZOOM - 1) {
      leaving.current = true
      onOpen(lead)
      return
    }
    const bounds = L.latLngBounds(cluster.places.map(({ place }) => [place.latitude, place.longitude]))
    const target = Math.min(
      MAX_ZOOM,
      Math.max(map.getZoom() + 1, map.getBoundsZoom(bounds, false, L.point(2 * PIN, 2 * PIN))),
    )
    if (moves()) map.flyTo(bounds.getCenter(), target, { duration: 0.5 })
    else map.setView(bounds.getCenter(), target, { animate: false })
  }

  return (
    <div className="relative flex-1 overflow-hidden">
      {/* At fractional display scales tiles leave hairline gaps, which Leaflet's plus-lighter blending lights up;
          a tile half a pixel larger covers them. */}
      <div
        ref={container}
        className="absolute inset-0 isolate bg-muted! font-sans outline-none focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-inset [&_.leaflet-tile]:size-[256.5px]! [&_.leaflet-tile]:mix-blend-normal! dark:[&_.leaflet-tile-pane]:brightness-80 dark:[&_.leaflet-tile-pane]:contrast-110 dark:[&_.leaflet-tile-pane]:saturate-75"
      />
      {pins.map((pin) =>
        createPortal(
          <PlacePin
            cluster={pin.cluster}
            onChoose={() => choose(pin.cluster)}
            onFocus={(event) => {
              // Only for the keyboard: a marker clicked is in view, and a pan would only move it away.
              if (event.currentTarget.matches(':focus-visible'))
                map?.panInside(pin.latLng, { padding: [2 * PIN, 2 * PIN] })
            }}
          />,
          pin.element,
          pin.key,
        ),
      )}
      <div className="absolute top-3 right-3 flex flex-col gap-2">
        <ZoomButton label={m.places_map_zoom_in()} disabled={zoom >= MAX_ZOOM} onClick={() => map?.zoomIn()}>
          <PlusIcon />
        </ZoomButton>
        <ZoomButton label={m.places_map_zoom_out()} disabled={zoom <= MIN_ZOOM} onClick={() => map?.zoomOut()}>
          <MinusIcon />
        </ZoomButton>
      </div>
      <p className="absolute right-2 bottom-2 left-2 ml-auto w-fit rounded-xl bg-frosted px-2.5 py-1 text-right text-xs text-foreground backdrop-blur-xl">
        <a href="https://www.openstreetmap.org/copyright" className="underline-offset-2 hover:underline">
          {m.places_map_osm()}
        </a>
        {' · '}
        {m.places_attribution()}{' '}
        <a href="https://www.geonames.org/" className="underline-offset-2 hover:underline">
          GeoNames
        </a>
      </p>
    </div>
  )
}

const moves = () => !window.matchMedia('(prefers-reduced-motion: reduce)').matches

function PlacePin({
  cluster,
  onChoose,
  onFocus,
}: {
  cluster: Cluster
  onChoose: () => void
  onFocus: (event: React.FocusEvent<HTMLButtonElement>) => void
}) {
  const lead = cluster.places[0]
  if (!lead) return null
  const label = `${namesOf(cluster.places)} · ${m.timeline_count({ count: cluster.assetCount, shown: formatCount(cluster.assetCount) })}`
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <button
            type="button"
            aria-label={label}
            onClick={onChoose}
            onFocus={onFocus}
            className="relative size-full rounded-xl bg-card p-0.5 shadow-md outline-none transition-transform hover:scale-105 focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
          />
        }
      >
        <img
          src={thumbnailUrl(lead.coverAssetId)}
          alt=""
          decoding="async"
          draggable={false}
          // Leaflet sizes images in its marker pane itself, unlayered, so this must win over it.
          className="size-full! rounded-lg bg-muted object-cover"
        />
        <span className="absolute -top-2 -right-2 min-w-6 rounded-full bg-primary px-1.5 text-xs leading-6 font-semibold text-primary-foreground tabular-nums">
          {formatCount(cluster.assetCount)}
        </span>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}

/** The first three cities, and how many more there are. */
function namesOf(places: readonly PlaceSummary[]): string {
  const cities = new Intl.ListFormat(getLocale(), { type: 'conjunction' })
  const names = places.map(({ place }) => place.city)
  if (names.length <= 3) return cities.format(names)
  const rest = names.length - 3
  return m.places_map_more({ places: names.slice(0, 3).join(', '), count: rest, shown: formatCount(rest) })
}

function ZoomButton({
  label,
  disabled,
  onClick,
  children,
}: {
  label: string
  disabled: boolean
  onClick: () => void
  children: React.ReactNode
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="secondary"
            size="icon"
            aria-label={label}
            disabled={disabled}
            onClick={onClick}
            className="shadow-md"
          />
        }
      >
        {children}
      </TooltipTrigger>
      <TooltipContent side="left">{label}</TooltipContent>
    </Tooltip>
  )
}
