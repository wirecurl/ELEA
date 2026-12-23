import L from 'leaflet'
import { LocateFixedIcon, MapPinIcon } from 'lucide-react'
import { useEffect, useEffectEvent, useState } from 'react'
import { createPortal } from 'react-dom'

import { MapButton, MapSurface } from '@/components/map/map-surface'
import type { Coordinates } from '@/lib/api/schema.gen'
import { mapMoves, MIN_ZOOM } from '@/lib/places-map'
import { m } from '@/paraglide/messages'

const PIN = 36
/** A place is shown about as wide as a city. */
const PLACE_ZOOM = 12
const WORLD = { lat: 20, lng: 0, zoom: MIN_ZOOM }

/** About a tenth of a metre. */
const round = (degrees: number) => Math.round(degrees * 1e6) / 1e6

/** A map to put one pin on: by a click, by dragging it, or in the middle of the map with Enter or a button. */
export default function PinMap({
  pin,
  found,
  onPin,
}: {
  pin: Coordinates | undefined
  /** A place chosen by name, which the map moves to. */
  found: Coordinates | undefined
  onPin: (pin: Coordinates) => void
}) {
  const [map, setMap] = useState<L.Map>()
  // Leaflet moves it with the map, React fills it.
  const [face] = useState(() => document.createElement('div'))
  const [view] = useState(() => (pin ? { lat: pin.latitude, lng: pin.longitude, zoom: PLACE_ZOOM } : WORLD))

  const place = useEffectEvent((latLng: L.LatLng) => {
    const { lat, lng } = latLng.wrap()
    onPin({ latitude: round(lat), longitude: round(lng) })
  })
  const { latitude, longitude } = pin ?? {}

  useEffect(() => {
    if (!map) return
    const container = map.getContainer()
    const onClick = (event: L.LeafletMouseEvent) => place(event.latlng)
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Enter' || event.target !== container) return
      event.preventDefault()
      place(map.getCenter())
    }
    map.on('click', onClick)
    container.addEventListener('keydown', onKey)
    return () => {
      map.off('click', onClick)
      container.removeEventListener('keydown', onKey)
    }
  }, [map])

  useEffect(() => {
    if (!map || latitude === undefined || longitude === undefined) return
    const icon = L.divIcon({ html: face, className: '', iconSize: [PIN, PIN], iconAnchor: [PIN / 2, PIN] })
    const marker = L.marker([latitude, longitude], { icon, keyboard: false, draggable: true }).addTo(map)
    marker.on('dragend', () => place(marker.getLatLng()))
    return () => {
      marker.remove()
    }
  }, [map, face, latitude, longitude])

  useEffect(() => {
    if (!map || !found) return
    const target = L.latLng(found.latitude, found.longitude)
    if (mapMoves()) map.flyTo(target, PLACE_ZOOM, { duration: 0.8 })
    else map.setView(target, PLACE_ZOOM, { animate: false })
  }, [map, found])

  return (
    <MapSurface
      label={m.correct_location_map()}
      view={view}
      onMap={setMap}
      controls={
        <MapButton
          label={m.correct_location_centre()}
          onClick={() => {
            if (!map) return
            const { lat, lng } = map.getCenter().wrap()
            onPin({ latitude: round(lat), longitude: round(lng) })
          }}
        >
          <LocateFixedIcon />
        </MapButton>
      }
      className="h-64 rounded-2xl sm:h-72"
    >
      {createPortal(
        <MapPinIcon className="size-9 cursor-grab fill-primary stroke-primary-foreground drop-shadow-md active:cursor-grabbing" />,
        face,
      )}
    </MapSurface>
  )
}
