import type { AssetSummary, TimelineAsset } from '@/lib/api/schema.gen'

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
    raw: asset.resources.some((resource) => resource.cameraRaw),
  }
}
