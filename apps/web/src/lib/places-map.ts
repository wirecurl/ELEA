import type { MapLanguage, MapTheme, PlaceSummary, TimelineScope } from '@/lib/api/schema.gen'
import { type PhotosSearch, searchOf, validatePhotosSearch } from '@/lib/timeline/views'

/** How the places page shows the places; chosen per browser. */
export type PlacesLayout = 'map' | 'grid'

const LAYOUT_STORAGE_KEY = 'elea-places-layout'

/** The saved choice, or the map when there is none or storage is unavailable. */
export function loadPlacesLayout(): PlacesLayout {
  try {
    return localStorage.getItem(LAYOUT_STORAGE_KEY) === 'grid' ? 'grid' : 'map'
  } catch {
    return 'map'
  }
}

/** Saves the choice; without storage it lasts until the page is reloaded. */
export function savePlacesLayout(layout: PlacesLayout): void {
  try {
    if (layout === 'map') localStorage.removeItem(LAYOUT_STORAGE_KEY)
    else localStorage.setItem(LAYOUT_STORAGE_KEY, layout)
  } catch {
    // Storage is unavailable; the choice still applies to this page.
  }
}

/** Where the server has the tiles that look like this, as Leaflet wants it. */
export function mapTiles(theme: MapTheme, language: MapLanguage, dense: boolean): string {
  return `/api/map/tiles/{z}/{x}/{y}?theme=${theme}&language=${language}&scale=${dense ? 2 : 1}`
}

/** The highest zoom level the server has tiles for. */
export const MAX_ZOOM = 19
/** Below this the world is narrower than most windows. */
export const MIN_ZOOM = 1

/** Whether a map may animate. */
export const mapMoves = () => !window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** Where the map looks: its centre and zoom level. */
export interface MapView {
  lat: number
  lng: number
  zoom: number
}

export interface PlacesSearch extends PhotosSearch, Partial<MapView> {}

const isNumberIn = (value: unknown, min: number, max: number): value is number =>
  typeof value === 'number' && Number.isFinite(value) && value >= min && value <= max

/** The scope, and the view of the map when the address names a whole one. */
export function validatePlacesSearch(search: Record<string, unknown>): PlacesSearch {
  const { lat, lng, zoom } = search
  const view =
    isNumberIn(lat, -90, 90) && isNumberIn(lng, -180, 180) && isNumberIn(zoom, MIN_ZOOM, MAX_ZOOM)
      ? { lat, lng, zoom: Math.round(zoom) }
      : {}
  return { ...validatePhotosSearch(search), ...view }
}

export function viewOf(search: PlacesSearch): MapView | undefined {
  const { lat, lng, zoom } = search
  return lat === undefined || lng === undefined || zoom === undefined ? undefined : { lat, lng, zoom }
}

/** Rounded to about a metre, so the address stays short. */
export function placesSearchOf(scope: TimelineScope, view: MapView | undefined): PlacesSearch {
  if (!view) return searchOf(scope)
  const round = (value: number) => Math.round(value * 1e5) / 1e5
  return { ...searchOf(scope), lat: round(view.lat), lng: round(view.lng), zoom: view.zoom }
}

let remembered: { scope: TimelineScope; view: MapView } | undefined

/** Keeps the map's view while the user looks at a place, for the way back. */
export function rememberMapView(scope: TimelineScope, view: MapView | undefined): void {
  remembered = view && { scope, view }
}

/** The address of the places of `scope`, with the map where the user left it. */
export function backToPlaces(scope: TimelineScope): PlacesSearch {
  return placesSearchOf(scope, remembered?.scope === scope ? remembered.view : undefined)
}

/** Places close enough on the map to share a marker. */
export interface Cluster {
  /** The most photographed first; it gives the marker its position and cover. */
  places: PlaceSummary[]
  assetCount: number
}

const TILE_SIZE = 256
const MERCATOR_LIMIT = 85.05112878

/** Web Mercator, as the tiles use it, in pixels of a world `worldSize` pixels wide. */
function project(latitude: number, longitude: number, worldSize: number) {
  const radians = (Math.max(-MERCATOR_LIMIT, Math.min(MERCATOR_LIMIT, latitude)) * Math.PI) / 180
  return {
    x: ((longitude + 180) / 360) * worldSize,
    y: ((1 - Math.asinh(Math.tan(radians)) / Math.PI) / 2) * worldSize,
  }
}

/**
 * Groups the places whose markers would overlap at `zoom`, `spacing` pixels apart, as the desktop app does: each place
 * joins the first group whose leading place is that close, the most photographed places leading.
 */
export function clusterPlaces(places: readonly PlaceSummary[], zoom: number, spacing: number): Cluster[] {
  const worldSize = TILE_SIZE * 2 ** Math.floor(zoom)
  const clusters: (Cluster & { x: number; y: number })[] = []
  const ordered = [...places].sort((a, b) => b.assetCount - a.assetCount)
  for (const summary of ordered) {
    const { x, y } = project(summary.place.latitude, summary.place.longitude, worldSize)
    const near = clusters.find((cluster) => {
      const across = Math.abs(cluster.x - x)
      // Across the antimeridian, the short way round.
      return Math.hypot(Math.min(across, worldSize - across), cluster.y - y) < spacing
    })
    if (near) {
      near.places.push(summary)
      near.assetCount += summary.assetCount
    } else {
      clusters.push({ places: [summary], assetCount: summary.assetCount, x, y })
    }
  }
  return clusters.map(({ places, assetCount }) => ({ places, assetCount }))
}
