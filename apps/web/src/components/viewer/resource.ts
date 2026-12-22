import type { Asset, AssetResource, ResourceRole } from '@/lib/api/schema.gen'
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

/** A photo with the motion video of a Live Photo, or its edit. */
export const isLivePhoto = (asset: Asset | undefined) =>
  asset?.kind === 'image' &&
  asset.resources.some((resource) => resource.role === 'pairedVideo' || resource.role === 'fullSizePairedVideo')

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

/**
 * The file a zoomed photo shows past its preview: the one it shows, when the browser decodes it and its size is
 * known. Videos, RAW files and HEIC stay at their preview.
 */
export function zoomOriginal(asset: Asset) {
  const shown = shownResource(asset)
  if (asset.kind !== 'image' || !shown?.mimeType || !DECODED.has(shown.mimeType) || !asset.width || !asset.height)
    return undefined
  return { resourceId: shown.id, width: asset.width, height: asset.height }
}
