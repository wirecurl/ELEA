import { useQueryClient } from '@tanstack/react-query'

import { useUndoable } from '@/components/corrections/use-correction'
import type { Adjustments, EditStep, PhotoEdit } from '@/lib/api/schema.gen'
import type { AppliedStyle } from '@/lib/edit-steps'
import { formatCount } from '@/lib/format'
import { sameEdit, UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { showEdits } from './show-edits'

/** Edits photos, shows them as edited at once and offers to undo it; what fails shows as a toast. */
export function usePhotoEdits() {
  const queryClient = useQueryClient()
  const { pending, correct } = useUndoable(
    (commandId) => ({ type: 'undoPhotoEdit', commandId }),
    (ids) => showEdits(queryClient, ids),
  )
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
    /** Lays a look or preset over photos, each over what it has. */
    style: (ids: readonly string[], { settings, strength, name }: AppliedStyle) =>
      correct(
        ids,
        (assetIds) => ({ type: 'adjustPhotos', assetIds, adjustments: settings, strength, mode: 'style', name }),
        m.style_applied({ count: ids.length, shown: formatCount(ids.length) }),
      ),
    /** Gives photos the light and colour of another. */
    paste: (ids: readonly string[], adjustments: Adjustments) =>
      correct(
        ids,
        (assetIds) => ({ type: 'adjustPhotos', assetIds, adjustments, strength: 100, mode: 'replace' }),
        m.style_applied({ count: ids.length, shown: formatCount(ids.length) }),
      ),
    reset: (assetId: string) =>
      correct([assetId], (assetIds) => ({ type: 'resetPhotoEdit', assetIds }), m.edit_reset_done()),
  }
}
