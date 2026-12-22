import type { AssetResource, ResourceRole } from '@/lib/api/schema.gen'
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
