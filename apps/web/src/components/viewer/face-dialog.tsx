import { PersonDialog } from '@/components/people/person-dialog'
import type { AssetFace, Command } from '@/lib/api/schema.gen'
import { usePeopleEdit } from '@/lib/commands/use-people-edit'
import { personName } from '@/lib/people'
import { uuidv7 } from '@/lib/uuid'
import { m } from '@/paraglide/messages'

import { useFaceActions } from './use-face-actions'

/** Asks who the face is. */
export function FaceDialog({
  face,
  libraryId,
  open,
  onOpenChange,
}: {
  face: AssetFace
  libraryId: string
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const { run } = usePeopleEdit()
  const { name, assign } = useFaceActions(face)
  // A group nobody named yet is named as a whole; a face that is in none, or in the wrong one, on its own.
  const group = face.person && name === undefined ? face.person : undefined
  const setName = (next: string) => {
    const command: Command = group
      ? { type: 'renamePerson', personId: group.id, name: next }
      : { type: 'createPerson', personId: uuidv7(), faces: { by: 'ids', faceIds: [face.id] }, name: next }
    return run(
      [command],
      m.person_named({ name: next }),
      group && (() => [{ type: 'renamePerson', personId: group.id, name: null }]),
    )
  }
  return (
    <PersonDialog
      open={open}
      onOpenChange={onOpenChange}
      title={m.person_name_title()}
      submit={m.ui_save()}
      libraryId={libraryId}
      except={face.person?.id}
      faceId={face.id}
      confirms={group !== undefined}
      onPerson={(other) =>
        group
          ? run(
              [{ type: 'mergePeople', personId: other.id, otherIds: [group.id] }],
              m.person_merged({ name: personName(other) }),
            )
          : assign(other)
      }
      onName={setName}
    />
  )
}
