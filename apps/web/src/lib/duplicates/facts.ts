import type { Camera, DuplicateAsset, KeepReason } from '@/lib/api/schema.gen'
import {
  formatBytes,
  formatCoordinates,
  formatCount,
  formatDateTime,
  formatDuration,
  formatList,
  formatOffset,
  formatPlace,
  formatWallClock,
} from '@/lib/format'
import { m } from '@/paraglide/messages'
import { getLocale } from '@/paraglide/runtime'

const FORMATS = new Map([
  ['image/jpeg', 'JPEG'],
  ['image/heic', 'HEIC'],
  ['image/heif', 'HEIF'],
  ['image/avif', 'AVIF'],
  ['image/png', 'PNG'],
  ['image/webp', 'WebP'],
  ['image/tiff', 'TIFF'],
  ['image/gif', 'GIF'],
  ['video/mp4', 'MP4'],
  ['video/quicktime', 'MOV'],
])

/** The file format as people know it, such as "HEIC" or "JPEG + RAW". */
export function formatName(asset: Pick<DuplicateAsset, 'mimeType' | 'raw'>): string | undefined {
  const name = asset.mimeType
    ? (FORMATS.get(asset.mimeType) ?? asset.mimeType.split('/').at(-1)?.toUpperCase())
    : undefined
  return asset.raw ? [name, 'RAW'].filter(Boolean).join(' + ') : name
}

const CODECS = new Map([
  ['avc1', 'H.264'],
  ['avc3', 'H.264'],
  ['hvc1', 'HEVC'],
  ['hev1', 'HEVC'],
  ['av01', 'AV1'],
  ['vp09', 'VP9'],
])

const pixels = (asset: DuplicateAsset) => (asset.width ?? 0) * (asset.height ?? 0)

const decimal = (value: number, digits: number) =>
  new Intl.NumberFormat(getLocale(), { maximumFractionDigits: digits }).format(value)

/** A shutter speed in seconds, such as "1/120 s" or "2.5 s". */
export function formatShutter(seconds: number): string {
  if (seconds >= 1) return m.duplicates_seconds({ seconds: decimal(seconds, 1) })
  return m.duplicates_seconds({ seconds: `1/${formatCount(Math.round(1 / seconds))}` })
}

/** The camera as people call it: the model alone when it already names the maker. */
export function cameraName(camera: Camera | null | undefined): string | undefined {
  const make = camera?.make ?? undefined
  const model = camera?.model ?? undefined
  if (make && model) return model.toLowerCase().startsWith(make.toLowerCase()) ? model : `${make} ${model}`
  return model ?? make
}

const coordinates = (asset: DuplicateAsset) =>
  asset.location ? formatCoordinates(asset.location.latitude, asset.location.longitude) : undefined

/** Where it was taken: the place nearest to it, else the coordinates. */
const locationName = (asset: DuplicateAsset) => (asset.place ? formatPlace(asset.place) : coordinates(asset))

const ratingName = ({ rating }: DuplicateAsset) => (rating == null ? undefined : m.rating_stars({ count: rating }))

const yesNo = (value: boolean) => (value ? m.duplicates_yes() : m.duplicates_no())

export type FactKey =
  | 'filename'
  | 'format'
  | 'dimensions'
  | 'size'
  | 'captured'
  | 'camera'
  | 'lens'
  | 'aperture'
  | 'shutter'
  | 'iso'
  | 'focalLength'
  | 'duration'
  | 'codec'
  | 'location'
  | 'library'
  | 'contributor'
  | 'arrived'
  | 'favourite'
  | 'rating'
  | 'keywords'
  | 'caption'
  | 'albums'
  | 'livePhoto'
  | 'stack'
  | 'metadata'

/** One line of the comparison: a field with each asset's value, empty where it has none. */
export interface Fact {
  key: FactKey
  label: string
  values: (string | undefined)[]
  /** Secondary text under each value, where the field has one. */
  details?: (string | undefined)[]
  /** Not every asset has the same value or detail. */
  differs: boolean
  /** The keep rule decided by this field. */
  deciding: boolean
}

type Describe = (asset: DuplicateAsset, context: Context) => string | undefined

interface Context {
  libraryName: (id: string) => string | undefined
}

/** The fields in the order they are shown, each with its label and how it reads. */
const FIELDS: readonly [FactKey, () => string, Describe][] = [
  ['filename', m.duplicates_fact_filename, (asset) => asset.filename ?? undefined],
  ['format', m.duplicates_fact_format, (asset) => formatName(asset)],
  [
    'dimensions',
    m.duplicates_fact_dimensions,
    (asset) =>
      asset.width && asset.height
        ? m.duplicates_dimensions({
            width: asset.width,
            height: asset.height,
            megapixels: decimal(pixels(asset) / 1_000_000, 1),
          })
        : undefined,
  ],
  ['size', m.duplicates_fact_size, (asset) => formatBytes(asset.size)],
  [
    'captured',
    m.duplicates_fact_captured,
    (asset) => {
      if (!asset.capture) return m.info_no_capture_time()
      const offset = asset.capture.offsetSeconds
      return [formatWallClock(asset.capture.local), typeof offset === 'number' ? formatOffset(offset) : undefined]
        .filter(Boolean)
        .join(' · ')
    },
  ],
  ['camera', m.duplicates_fact_camera, (asset) => cameraName(asset.camera)],
  ['lens', m.duplicates_fact_lens, (asset) => asset.camera?.lens ?? undefined],
  [
    'aperture',
    m.duplicates_fact_aperture,
    (asset) => (asset.exposure?.fNumber ? `ƒ/${decimal(asset.exposure.fNumber, 1)}` : undefined),
  ],
  [
    'shutter',
    m.duplicates_fact_shutter,
    (asset) => (asset.exposure?.exposureTime ? formatShutter(asset.exposure.exposureTime) : undefined),
  ],
  ['iso', m.duplicates_fact_iso, (asset) => (asset.exposure?.iso ? formatCount(asset.exposure.iso) : undefined)],
  [
    'focalLength',
    m.duplicates_fact_focal_length,
    (asset) =>
      asset.exposure?.focalLength
        ? m.duplicates_millimetres({ millimetres: decimal(asset.exposure.focalLength, 1) })
        : undefined,
  ],
  [
    'duration',
    m.duplicates_fact_duration,
    (asset) =>
      asset.kind === 'video' && typeof asset.durationMs === 'number' ? formatDuration(asset.durationMs) : undefined,
  ],
  [
    'codec',
    m.duplicates_fact_codec,
    (asset) => (asset.codec ? (CODECS.get(asset.codec) ?? asset.codec.toUpperCase()) : undefined),
  ],
  ['location', m.duplicates_fact_location, locationName],
  ['library', m.duplicates_fact_library, (asset, context) => context.libraryName(asset.libraryId)],
  ['contributor', m.duplicates_fact_contributor, (asset) => asset.contributor.name],
  ['arrived', m.duplicates_fact_arrived, (asset) => formatDateTime(asset.createdAt)],
  ['favourite', m.duplicates_fact_favourite, (asset) => yesNo(asset.favourite)],
  ['rating', m.rating, ratingName],
  ['keywords', m.keywords, (asset) => (asset.keywords.length > 0 ? formatList(asset.keywords) : undefined)],
  ['caption', m.duplicates_fact_caption, (asset) => asset.caption ?? undefined],
  ['albums', m.duplicates_fact_albums, (asset) => formatCount(asset.albumCount)],
  ['livePhoto', m.duplicates_fact_live_photo, (asset) => yesNo(asset.livePhoto)],
  ['stack', m.duplicates_fact_stack, (asset) => yesNo(Boolean(asset.stackId))],
  ['metadata', m.duplicates_fact_metadata, (asset) => formatCount(asset.metadataTags)],
]

/** The fields with secondary text: the coordinates under a place's name. */
const DETAILS: Partial<Record<FactKey, Describe>> = {
  location: (asset) => (asset.place ? coordinates(asset) : undefined),
}

/** The field each keep rule decides by. */
const DECIDED_BY: Record<KeepReason, FactKey> = {
  sharedLibrary: 'library',
  morePixels: 'dimensions',
  originalFormat: 'format',
  moreMetadata: 'metadata',
  largerFile: 'size',
  arrivedFirst: 'arrived',
}

/**
 * The fields of the assets line by line, without those none of them has. A field the keep rule decided by is shown
 * even when it reads the same, as a file size may round to the same text.
 */
export function facts(assets: readonly DuplicateAsset[], keepReason: KeepReason, context: Context): Fact[] {
  return FIELDS.flatMap(([key, label, describe]) => {
    const values = assets.map((asset) => describe(asset, context))
    if (values.every((value) => value === undefined)) return []
    const detail = DETAILS[key]
    const details = detail ? assets.map((asset) => detail(asset, context)) : undefined
    const differs =
      values.some((value) => value !== values[0]) || Boolean(details?.some((value) => value !== details[0]))
    return [{ key, label: label(), values, details, differs, deciding: DECIDED_BY[keepReason] === key }]
  })
}

/** What sets an asset apart from the others of its group at a glance. */
export interface Standout {
  key:
    | 'pixels'
    | 'format'
    | 'location'
    | 'captured'
    | 'camera'
    | 'caption'
    | 'favourite'
    | 'rating'
    | 'keywords'
    | 'albums'
    | 'live'
  label: string
}

/**
 * Per asset, what it has that the others lack or have less of: more pixels by a noticeable factor, its format when
 * the formats differ, a location, a capture time from its file, camera data, a caption, the favourite, stars, keywords,
 * albums and the motion of a Live Photo.
 */
export function standouts(assets: readonly DuplicateAsset[]): Map<string, Standout[]> {
  const result = new Map<string, Standout[]>()
  const formats = new Set(assets.map((asset) => formatName(asset)))
  for (const asset of assets) {
    const others = assets.filter((other) => other.id !== asset.id)
    const lacking = (has: (other: DuplicateAsset) => boolean) => has(asset) && others.some((other) => !has(other))
    const found: Standout[] = []
    const fewest = Math.min(...others.map(pixels))
    const factor = fewest > 0 ? pixels(asset) / fewest : 0
    if (factor >= 1.2 && others.every((other) => pixels(other) < pixels(asset))) {
      found.push({ key: 'pixels', label: m.duplicates_standout_pixels({ factor: decimal(factor, 1) }) })
    }
    const format = formatName(asset)
    // A RAW counts here as well, since it is part of the format's name.
    if (formats.size > 1 && format) found.push({ key: 'format', label: format })
    if (lacking((other) => Boolean(other.location))) found.push({ key: 'location', label: m.duplicates_location() })
    if (lacking((other) => Boolean(other.capture) && other.capture?.source !== 'client')) {
      found.push({ key: 'captured', label: m.duplicates_standout_captured() })
    }
    if (lacking((other) => Boolean(cameraName(other.camera)))) {
      found.push({ key: 'camera', label: m.duplicates_standout_camera() })
    }
    if (lacking((other) => Boolean(other.caption))) found.push({ key: 'caption', label: m.duplicates_fact_caption() })
    if (lacking((other) => other.favourite)) found.push({ key: 'favourite', label: m.duplicates_favourite() })
    const stars = ratingName(asset)
    if (stars && lacking((other) => (other.rating ?? 0) >= (asset.rating ?? 0))) {
      found.push({ key: 'rating', label: stars })
    }
    if (lacking((other) => other.keywords.length > 0)) found.push({ key: 'keywords', label: m.keywords() })
    if (lacking((other) => other.albumCount > 0)) {
      found.push({ key: 'albums', label: m.duplicates_albums({ count: asset.albumCount }) })
    }
    if (lacking((other) => other.livePhoto)) found.push({ key: 'live', label: m.duplicates_fact_live_photo() })
    result.set(asset.id, found)
  }
  return result
}
