import { useUndoable } from '@/components/corrections/use-correction'
import type { EditStep, PhotoEdit } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { sameEdit, UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

/** Edits photos and offers to undo it; what fails shows as a toast. */
export function usePhotoEdits() {
  const { pending, correct } = useUndoable((commandId) => ({ type: 'undoPhotoEdit', commandId }))
  return {
    pending,
    /** Saves an edit with the steps that led to it. */
    set: (assetId: string, edit: PhotoEdit, steps: EditStep[]) =>
      correct(
        [assetId],
        () => ({ type: 'setPhotoEdit', assetId, edit, steps }),
        sameEdit(edit, UNEDITED) ? m.edit_reset_done() : m.edit_saved(),
      ),
    /** Turns photos clockwise by quarters. */
    turn: (ids: readonly string[], quarterTurns: 1 | 3) =>
      correct(
        ids,
        (assetIds) => ({ type: 'turnPhotos', assetIds, quarterTurns }),
        m.edit_turned({ count: ids.length, shown: formatCount(ids.length) }),
      ),
    reset: (assetId: string) =>
      correct([assetId], (assetIds) => ({ type: 'resetPhotoEdit', assetIds }), m.edit_reset_done()),
  }
}
