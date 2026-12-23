import type { AlbumItem, AssetSummary, PublicAsset, TimelineAsset } from '@/lib/api/schema.gen'
import type { GridAsset } from '@/lib/timeline/layout'

/** An asset of a list, such as an album or the trash, as a grid tile shows it: on its own, never as a stack. */
export function tileOf(asset: AssetSummary): TimelineAsset {
  const { width, height } = asset
  return {
    id: asset.id,
    libraryId: asset.libraryId,
    contributorId: asset.contributorId,
    kind: asset.kind,
    aspectRatio: width && height ? width / height : 1,
    thumbhash: asset.thumbhash,
    capture: asset.capture,
    durationMs: asset.durationMs,
    favourite: asset.favourite,
    livePhoto: asset.livePhoto,
    raw: asset.resources.some((resource) => resource.cameraRaw),
  }
}

/** An asset seen through an album link or a shared album alone, as a grid tile shows it. */
export function publicTileOf(asset: PublicAsset): GridAsset {
  const { width, height } = asset
  return {
    id: asset.id,
    kind: asset.kind,
    aspectRatio: width && height ? width / height : 1,
    thumbhash: asset.thumbhash,
    capture: asset.capturedLocal ? { local: asset.capturedLocal } : null,
    durationMs: asset.durationMs,
    favourite: false,
    livePhoto: asset.livePhoto,
    raw: false,
  }
}

/** An entry of an album as a grid tile shows it. */
export const itemTileOf = ({ asset }: AlbumItem): GridAsset =>
  asset.source === 'library' ? tileOf(asset) : publicTileOf(asset.picture)
