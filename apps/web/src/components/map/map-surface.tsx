import 'leaflet/dist/leaflet.css'

import { cn } from 'cn'
import L from 'leaflet'
import { MinusIcon, PlusIcon } from 'lucide-react'
import { type ReactNode, useEffect, useEffectEvent, useRef, useState } from 'react'

import { IconButton } from '@/components/icon-button'
import { MapCredit } from '@/components/map/map-credit'
import { useDenseScreen } from '@/hooks/use-dense-screen'
import { useTheme } from '@/hooks/use-theme'
import { MAX_ZOOM, mapMoves, mapTiles, type MapView, MIN_ZOOM } from '@/lib/places-map'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

const INPUTS = ['pointerdown', 'click', 'wheel', 'keydown'] as const

/**
 * A map with zoom buttons and its attribution, which folds up once the user moves the map, looking at
 * `view` when it opens. `onMap` gets the Leaflet map to work with, and nothing once it is gone.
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
  const surface = useRef<HTMLDivElement>(null)
  const container = useRef<HTMLDivElement>(null)
  const [map, setMap] = useState<L.Map>()
  const [zoom, setZoom] = useState(MIN_ZOOM)
  const [moved, setMoved] = useState(false)
  const { resolved } = useTheme()
  const tiles = mapTiles(resolved, getLocale(), useDenseScreen())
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
    // A window may show more than the world, and the background goes on beyond it.
    created.on('move', () => {
      const edge = (latitude: number) => `${created.latLngToContainerPoint([latitude, 0]).y}px`
      surface.current?.style.setProperty('--map-north', edge(90))
      surface.current?.style.setProperty('--map-south', edge(-90))
    })
    // Leaflet tells of a move alike whether the map fits itself to what it shows or the user moves it.
    let touched = false
    const listening = new AbortController()
    for (const input of INPUTS)
      surface.current?.addEventListener(input, () => (touched = true), {
        capture: true,
        passive: true,
        signal: listening.signal,
      })
    created.on('movestart', () => {
      if (touched) setMoved(true)
    })
    start(created)
    created.getContainer().setAttribute('role', 'region')
    announce(created)
    return () => {
      listening.abort()
      created.remove()
      announce(undefined)
    }
  }, [])

  useEffect(() => {
    if (!map) return
    const layer = L.tileLayer(tiles, { minZoom: MIN_ZOOM, maxZoom: MAX_ZOOM }).addTo(map)
    return () => {
      layer.remove()
    }
  }, [map, tiles])

  return (
    <div ref={surface} className={cn('relative overflow-hidden bg-map', className)}>
      {/* At fractional display scales tiles leave hairline gaps, which Leaflet's plus-lighter blending lights up;
          a tile half a pixel larger covers them. */}
      <div
        ref={container}
        aria-label={label}
        // Leaflet adds classes of its own, which a change here would take away.
        className="absolute inset-0 isolate bg-transparent! font-sans outline-none focus-visible:ring-3 focus-visible:ring-ring focus-visible:ring-inset [&_.leaflet-tile]:size-[256.5px]! [&_.leaflet-tile]:mix-blend-normal!"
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
      <MapCredit folded={moved} />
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
    <IconButton
      variant="secondary"
      label={label}
      side="left"
      disabled={disabled}
      onClick={onClick}
      className="shadow-md"
    >
      {children}
    </IconButton>
  )
}
