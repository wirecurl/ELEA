import { useQuery, useQueryClient } from '@tanstack/react-query'

import { type CorrectOptions, useUndoable } from '@/components/corrections/use-correction'
import { assetQuery, serverInfoQuery } from '@/lib/api/endpoints'
import type { CommandResult, EditStep, EditStyle, PhotoEdit, VersionNames, VersionRefusal } from '@/lib/api/schema.gen'
import { RAW_SINCE } from '@/lib/base'
import type { CopiedColour } from '@/lib/copied-colour'
import { styleWords } from '@/lib/edit-words'
import { formatCount } from '@/lib/format'
import { type EditState, sameEdit, UNEDITED } from '@/lib/photo-edit'
import { forgetLight } from '@/lib/relight/light'
import { EYES_SINCE } from '@/lib/retouch/eyes'
import { MAX_VERSIONS } from '@/lib/versions'
import { m } from '@/paraglide/messages'

import { showEdits } from './show-edits'

/** Few enough photos that the user sees how it goes on, each of which takes the server some milliseconds. */
export const STYLED_AT_ONCE = 100

const changedWords = (count: number) => m.style_applied({ count, shown: formatCount(count) })

const REFUSALS: Record<VersionRefusal, () => string> = {
  invalidName: m.version_refused_name,
  tooManyVersions: () => m.version_refused_many({ max: formatCount(MAX_VERSIONS) }),
  original: m.version_refused_original,
}

/** Why the server did not keep an edit as a version, which it saved all the same. */
const refusalOf = ([answer]: readonly CommandResult[]) => answer?.versionRefused

/** Edits photos, shows them as edited at once and offers to undo it; what fails shows as a toast. */
export function usePhotoEdits() {
  const queryClient = useQueryClient()
  const { editing = 0 } = useQuery(serverInfoQuery).data ?? {}
  /** Without a word about one of these the server takes an edit for that of an app that does not know them. */
  const told = (edit: PhotoEdit): PhotoEdit => ({
    perspective: {},
    masks: [],
    retouch: [],
    // An older one refuses what it does not know.
    ...(editing >= EYES_SINCE && { eyes: [] }),
    ...(editing >= RAW_SINCE && { raw: 0 }),
    ...edit,
  })
  const { pending, correct } = useUndoable(
    (commandId) => ({ type: 'undoPhotoEdit', commandId }),
    (ids) => showEdits(queryClient, ids),
  )
  return {
    pending,
    /** Saves an edit with the steps that led to it, and keeps it as a version under a name of `keep`. */
    set: async (assetId: string, { edit, style }: EditState, steps: EditStep[], keep?: VersionNames) => {
      const isDone = await correct(
        [assetId],
        () => ({ type: 'setPhotoEdit', assetId, edit: told(edit), style, steps, keep }),
        (_, answers) => {
          if (sameEdit(edit, UNEDITED)) return m.edit_reset_done()
          return keep && !refusalOf(answers) ? m.version_saved({ name: keep.name }) : m.edit_saved()
        },
        {
          description: (answers) => {
            const refusal = refusalOf(answers)
            return refusal && REFUSALS[refusal]()
          },
        },
      )
      // The server has it start from the picture where the light is of no use after all.
      const kept = queryClient.getQueryData(assetQuery(assetId).queryKey)
      if (isDone && edit.raw && kept && !kept.edit?.settings.raw) forgetLight(queryClient, assetId)
      return isDone
    },
    /** Goes to a state the photo had before; `name` is what that is called. */
    goTo: (assetId: string, { edit, style }: EditState, name: string) =>
      correct([assetId], () => ({ type: 'setPhotoEdit', assetId, edit: told(edit), style }), m.version_shown({ name })),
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
    paste: (ids: readonly string[], { adjustments, style, raw }: CopiedColour) =>
      correct(
        ids,
        (assetIds) => ({ type: 'adjustPhotos', assetIds, adjustments, strength: 100, mode: 'replace', style, raw }),
        changedWords,
        { description: style && styleWords(style) },
      ),
    reset: (assetId: string) =>
      correct([assetId], (assetIds) => ({ type: 'resetPhotoEdit', assetIds }), m.edit_reset_done()),
  }
}
