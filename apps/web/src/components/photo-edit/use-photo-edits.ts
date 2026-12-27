import { useQueryClient } from '@tanstack/react-query'

import { type CorrectOptions, useUndoable } from '@/components/corrections/use-correction'
import type { EditStep, EditStyle } from '@/lib/api/schema.gen'
import type { CopiedColour } from '@/lib/copied-colour'
import { styleWords } from '@/lib/edit-words'
import { formatCount } from '@/lib/format'
import { type EditState, sameEdit, UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { showEdits } from './show-edits'

/** Few enough photos that the user sees how it goes on, each of which takes the server some milliseconds. */
export const STYLED_AT_ONCE = 100

const changedWords = (count: number) => m.style_applied({ count, shown: formatCount(count) })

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
    set: (assetId: string, { edit, style }: EditState, steps: EditStep[]) =>
      correct(
        [assetId],
        // Without a word about one of these the server takes it for the edit of an app that does not know them.
        () => {
          const told = { perspective: {}, masks: [], retouch: [], ...edit }
          return { type: 'setPhotoEdit', assetId, edit: told, style, steps }
        },
        sameEdit(edit, UNEDITED) ? m.edit_reset_done() : m.edit_saved(),
      ),
    /** Turns photos clockwise by quarters. */
    turn: (ids: readonly string[], quarterTurns: 1 | 3) =>
      correct(
        ids,
        (assetIds) => ({ type: 'turnPhotos', assetIds, quarterTurns }),
        (count) => m.edit_turned({ count, shown: formatCount(count) }),
      ),
    /** Lays a look or preset on photos, on each in the place of the one it has. */
    style: (
      ids: readonly string[],
      style: EditStyle,
      report: Required<Pick<CorrectOptions, 'onProgress' | 'onLeftOut'>>,
    ) => {
      const { adjustments = {}, name, exact, strength } = style
      return correct(
        ids,
        (assetIds) => ({ type: 'adjustPhotos', assetIds, adjustments, strength, mode: 'style', exact, name }),
        changedWords,
        { ...report, size: STYLED_AT_ONCE, leaveOut: 'photos_not_ready', description: styleWords(style) },
      )
    },
    /** Gives photos the light and colour of another. */
    paste: (ids: readonly string[], { adjustments, style }: CopiedColour) =>
      correct(
        ids,
        (assetIds) => ({ type: 'adjustPhotos', assetIds, adjustments, strength: 100, mode: 'replace', style }),
        changedWords,
        { description: style && styleWords(style) },
      ),
    reset: (assetId: string) =>
      correct([assetId], (assetIds) => ({ type: 'resetPhotoEdit', assetIds }), m.edit_reset_done()),
  }
}
