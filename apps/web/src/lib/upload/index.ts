import { useSyncExternalStore } from 'react'

import { cancelUpload, isKnown, sha256, uploadInParts, uploadPlain } from './api'
import { UploadQueue } from './queue'

/** The app's one upload queue, shared by every page. */
export const uploads = new UploadQueue({ transport: { sha256, isKnown, uploadPlain, uploadInParts, cancelUpload } })

export const useUploads = () => useSyncExternalStore(uploads.subscribe, uploads.items)

/** How long the timeline keeps asking for the thumbnails of files uploaded from this page. */
const THUMBNAIL_WAIT_MS = 10 * 60 * 1000
const uploadedAt = new Map<string, number>()
uploads.onUploaded(({ assetId }) => uploadedAt.set(assetId, Date.now()))

/** Whether the asset was uploaded from this page a short while ago, so its thumbnail may still be on its way. */
export function awaitsThumbnail(assetId: string, now = Date.now()): boolean {
  const at = uploadedAt.get(assetId)
  return at !== undefined && now - at < THUMBNAIL_WAIT_MS
}
