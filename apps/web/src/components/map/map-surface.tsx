import 'leaflet/dist/leaflet.css'

import { cn } from 'cn'
import L from 'leaflet'
import { MinusIcon, PlusIcon } from 'lucide-react'
import { type ReactNode, useEffect, useEffectEvent, useRef, useState } from 'react'

import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { MAX_ZOOM, mapMoves, type MapView, MIN_ZOOM } from '@/lib/places-map'
import { m } from '@/paraglide/messages'

const TILES = '/api/map/tiles/{z}/{x}/{y}'

/**
 * An OpenStreetMap map with zoom buttons and its attribution, looking at `view` when it opens. `onMap` gets the
 * Leaflet map to work with, and nothing once it is gone.
 */
export function MapSurface({
  label,
  view,
  onMap,
  controls,
  className,
  children,
}: {
  label: string
  view?: MapView
  onMap: (map: L.Map | undefined) => void
  /** Buttons under those that zoom. */
  controls?: ReactNode
  className?: string
  children?: ReactNode
}) {
  const container = useRef<HTMLDivElement>(null)
  const [map, setMap] = useState<L.Map>()
  const [zoom, setZoom] = useState(MIN_ZOOM)
  const start = useEffectEvent((created: L.Map) => {
    if (view) created.setView([view.lat, view.lng], view.zoom, { animate: false })
  })
  const announce = useEffectEvent((next: L.Map | undefined) => {
    setMap(next)
    onMap(next)
  })

  useEffect(() => {
    if (!container.current) return
    const motion = mapMoves()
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
    created.on('zoomend', () => setZoom(created.getZoom()))
    start(created)
    L.tileLayer(TILES, { minZoom: MIN_ZOOM, maxZoom: MAX_ZOOM }).addTo(created)
    created.getContainer().setAttribute('role', 'region')
    announce(created)
    return () => {
      created.remove()
      announce(undefined)
    }
  }, [])

  return (
    <div className={cn('relative overflow-hidden', className)}>
      {/* At fractional display scales tiles leave hairline gaps, which Leaflet's plus-lighter blending lights up;
          a tile half a pixel larger covers them. */}
      <div
        ref={container}
        aria-label={label}
        className="absolute inset-0 isolate bg-muted! font-sans outline-none focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-inset [&_.leaflet-tile]:size-[256.5px]! [&_.leaflet-tile]:mix-blend-normal! dark:[&_.leaflet-tile-pane]:brightness-80 dark:[&_.leaflet-tile-pane]:contrast-110 dark:[&_.leaflet-tile-pane]:saturate-75"
      />
      {children}
      <div className="absolute top-3 right-3 flex flex-col gap-2">
        <MapButton label={m.places_map_zoom_in()} disabled={zoom >= MAX_ZOOM} onClick={() => map?.zoomIn()}>
          <PlusIcon />
        </MapButton>
        <MapButton label={m.places_map_zoom_out()} disabled={zoom <= MIN_ZOOM} onClick={() => map?.zoomOut()}>
          <MinusIcon />
        </MapButton>
        {controls}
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

/** A button over the map. */
export function MapButton({
  label,
  disabled,
  onClick,
  children,
}: {
  label: string
  disabled?: boolean
  onClick: () => void
  children: ReactNode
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
