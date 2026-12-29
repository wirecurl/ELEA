import { DownloadIcon } from 'lucide-react'

import { originalUrl, resourcePreviewUrl, trimmedUrl, uneditedPreviewUrl, uneditedUrl } from '@/lib/api/endpoints'
import type { Asset, AssetResource, ResourceRole } from '@/lib/api/schema.gen'
import type { MenuEntry } from '@/lib/entries'
import { saveOnceMade } from '@/lib/made-download'
import type { PhotoFile } from '@/lib/readable'
import { DECODED } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

const ROLES: Record<ResourceRole, () => string> = {
  photo: m.role_photo,
  video: m.role_video,
  audio: m.role_audio,
  alternatePhoto: m.role_alternate_photo,
  fullSizePhoto: m.role_full_size_photo,
  fullSizeVideo: m.role_full_size_video,
  pairedVideo: m.role_paired_video,
  fullSizePairedVideo: m.role_full_size_paired_video,
  adjustmentData: m.role_adjustment_data,
  adjustmentBasePhoto: m.role_adjustment_base_photo,
  adjustmentBaseVideo: m.role_adjustment_base_video,
  adjustmentBasePairedVideo: m.role_adjustment_base_paired_video,
  photoProxy: m.role_photo_proxy,
  sidecar: m.role_sidecar,
}

export const roleName = (role: ResourceRole) => ROLES[role]()

/** A file's name as it arrived, else what it is to its asset. */
export const resourceName = (resource: AssetResource) => resource.originalFilename ?? roleName(resource.role)

/** Where a resource comes in the server's choice of what an asset shows, best first. */
function shownRank(asset: Asset, resource: AssetResource) {
  const [full, plain] = asset.kind === 'video' ? ['fullSizeVideo', 'video'] : ['fullSizePhoto', 'photo']
  if (
    asset.display === 'raw' &&
    resource.cameraRaw &&
    (resource.role === 'photo' || resource.role === 'alternatePhoto')
  )
    return 0
  if (!resource.cameraRaw && resource.role === full) return 1
  if (!resource.cameraRaw && resource.role === plain) return 2
  return resource.id === asset.primaryResourceId ? 3 : 4
}

/** The file whose preview the asset shows, chosen as the server chooses it: its RAW, an edit, its original. */
export function shownResource(asset: Asset): AssetResource | undefined {
  return asset.resources.toSorted(
    (a, b) => shownRank(asset, a) - shownRank(asset, b) || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0),
  )[0]
}

/** A photo at its full size, in a file or a JPEG of it that the browser decodes. */
export interface FullSize extends PhotoFile {
  width: number
  height: number
}

const sized = (file: PhotoFile | undefined, width?: number | null, height?: number | null): FullSize | undefined =>
  file && width && height ? { ...file, width, height } : undefined

/**
 * What a zoomed photo shows past its preview: the server's picture of its edit, else the file it shows, when its size is
 * known. Videos stay at their preview.
 */
export function zoomOriginal(asset: Asset): FullSize | undefined {
  const edited = asset.edit?.rendering
  if (edited)
    return sized({ mimeType: 'image/jpeg', url: originalUrl(asset.id, edited.id) }, edited.width, edited.height)
  return sized(uneditedFile(asset), asset.width, asset.height)
}

/** The photo an edit made here starts from, in full size. */
export function uneditedFile(asset: Asset): PhotoFile | undefined {
  const file = shownResource(asset)
  if (asset.kind !== 'image' || !file?.mimeType) return undefined
  return { mimeType: file.mimeType, url: originalUrl(asset.id, file.id), jpeg: uneditedUrl(asset.id, file.id) }
}

const byArrival = (a: AssetResource, b: AssetResource) => (a.id < b.id ? -1 : 1)

/** The photo as it was taken, when the asset shows what a phone or another program made of it since. */
export function untouchedResource(asset: Asset): AssetResource | undefined {
  const shown = shownResource(asset)
  // The RAW of a pair is chosen as such, and is as the camera took it.
  if (asset.kind !== 'image' || !shown || shown.cameraRaw) return undefined
  const photos = asset.resources.filter(({ role, id }) => role === 'photo' && id !== shown.id).toSorted(byArrival)
  const processed = photos.find(({ cameraRaw }) => !cameraRaw)
  if (shown.role === 'fullSizePhoto') return processed ?? photos[0]
  return processed && processed.id < shown.id ? processed : undefined
}

/** A photo as it was taken, beside what is shown of it. */
export interface OriginalPicture {
  preview: string
  file?: AssetResource
  /** The same for a close look. */
  full?: FullSize
}

/**
 * The picture to show as the original of a photo: that of the untouched photo, else the one without the edit made
 * here, when the photo shows as `edited`. There is none when the photo shows as it was taken, which for a RAW pair is
 * the file it shows and for a Live Photo its still.
 */
export function originalPicture(asset: Asset, edited: boolean): OriginalPicture | undefined {
  const untouched = untouchedResource(asset)
  if (untouched) {
    const { id, mimeType, width, height } = untouched
    // The server makes a JPEG only of the file an asset shows.
    const file = mimeType && DECODED.has(mimeType) ? { mimeType, url: originalUrl(asset.id, id) } : undefined
    return { preview: resourcePreviewUrl(asset.id, id), file: untouched, full: sized(file, width, height) }
  }
  const shown = shownResource(asset)
  return edited
    ? {
        preview: uneditedPreviewUrl(asset.id, shown?.id),
        file: shown,
        full: sized(uneditedFile(asset), shown?.width, shown?.height),
      }
    : undefined
}

/**
 * The download of an asset: its file, or when there are several, an edit or a trim, a choice that says which is as shown
 * and which are originals.
 */
export function downloadOf(asset: Asset): MenuEntry {
  const edited = asset.edit?.rendering
  const files = asset.resources.map((resource) => ({
    key: resource.id,
    label: resourceName(resource),
    icon: DownloadIcon,
    href: originalUrl(asset.id, resource.id),
  }))
  const shown: MenuEntry | undefined = edited
    ? { key: 'edited', label: m.viewer_download_edited(), icon: DownloadIcon, href: originalUrl(asset.id, edited.id) }
    : asset.trim
      ? {
          key: 'trimmed',
          label: m.viewer_download_trimmed(),
          icon: DownloadIcon,
          run: () => void saveOnceMade(trimmedUrl(asset.id)),
        }
      : undefined
  const [only] = files
  if (only && files.length === 1 && !shown) return { ...only, key: 'download', label: m.viewer_download() }
  return {
    key: 'download',
    label: m.viewer_download_menu(),
    icon: DownloadIcon,
    groups: shown ? [[shown], { title: m.viewer_download_originals(), entries: files }] : [files],
  }
}
