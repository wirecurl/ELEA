import { useUndoable } from '@/components/corrections/use-correction'
import type { VideoTrim } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

/** Trims videos and offers to undo it; what fails shows as a toast. */
export function useVideoTrims() {
  const { pending, correct } = useUndoable((commandId) => ({ type: 'undoVideoTrim', commandId }))
  return {
    pending,
    set: (assetId: string, trim: VideoTrim) =>
      correct([assetId], () => ({ type: 'setVideoTrim', assetId, trim }), m.trim_saved()),
    /** Shows all of the video again. */
    reset: (assetId: string) =>
      correct([assetId], (assetIds) => ({ type: 'resetVideoTrim', assetIds }), m.trim_reset_done()),
  }
}
