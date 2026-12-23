import { toast } from 'sonner'

import type { AssetFace, FacePerson, FaceSelection } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { usePeopleEdit } from '@/lib/commands/use-people-edit'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

/** What can be done about a face in a photo, the same in the info and on the photo. */
export function useFaceActions(face: AssetFace) {
  const edit = usePeopleEdit()
  const cover = useCommand()
  const faces: FaceSelection = { by: 'ids', faceIds: [face.id] }
  const { person } = face
  const name = person?.name ?? undefined
  return {
    face,
    name,
    /** Who the server believes it is, while nobody said. */
    suggestion: name === undefined ? (face.suggestion ?? undefined) : undefined,
    pending: edit.pending,
    assign: (to: { id: string; name?: string | null }) =>
      edit.run([{ type: 'assignFaces', personId: to.id, faces }], m.face_assigned({ name: personName(to) })),
    reject: (from: FacePerson) =>
      void edit.run(
        [{ type: 'rejectFaces', personId: from.id, faces }],
        from.name == null ? m.face_removed() : m.face_not_named({ name: from.name }),
      ),
    setCover: (of: FacePerson) =>
      cover.mutate(
        { type: 'setPersonCover', personId: of.id, faceId: face.id },
        { onSuccess: () => toast.success(m.person_cover_set()) },
      ),
    dismiss: () =>
      void edit.run(
        [{ type: 'dismissFace', faceId: face.id }],
        face.drawn ? m.face_frame_removed() : m.face_dismissed(),
      ),
  }
}

export type FaceActions = ReturnType<typeof useFaceActions>

/** What a control for the face is called to those who cannot see which face it is at. */
export function faceActionsLabel({ face, suggestion }: FaceActions, position: { position: string; count: string }) {
  const known = suggestion ?? face.person
  return known?.name == null ? m.face_actions(position) : m.person_actions({ name: known.name })
}
