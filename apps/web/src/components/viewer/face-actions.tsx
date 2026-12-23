import { Link } from '@tanstack/react-router'
import {
  BanIcon,
  CheckIcon,
  ImageIcon,
  ImagesIcon,
  PencilIcon,
  SquareDashedIcon,
  Trash2Icon,
  UserPenIcon,
  UserXIcon,
  XIcon,
} from 'lucide-react'

import { PersonDialog } from '@/components/people/person-dialog'
import { DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator } from '@/components/ui/dropdown-menu'
import type { AssetFace, Command } from '@/lib/api/schema.gen'
import { usePeopleEdit } from '@/lib/commands/use-people-edit'
import { isCutAway } from '@/lib/face-tags'
import { personName } from '@/lib/people'
import { uuidv7 } from '@/lib/uuid'
import { m } from '@/paraglide/messages'

import { type FaceActions, useFaceActions } from './use-face-actions'

/** The menu of a face; `onAsk` opens its {@link FaceDialog}, `onMove` starts moving a frame somebody drew. */
export function FaceMenu({
  actions: { face, name, suggestion, assign, reject, setCover, dismiss },
  onAsk,
  onMove,
  ...props
}: {
  actions: FaceActions
  onAsk: () => void
  onMove: (faceId: string) => void
} & Parameters<typeof DropdownMenuContent>[0]) {
  const { person } = face
  const unknown = name === undefined && !suggestion
  return (
    <DropdownMenuContent className="w-60" {...props}>
      {suggestion && (
        <>
          <DropdownMenuItem onClick={() => void assign(suggestion)}>
            <CheckIcon />
            {m.face_yes({ name: personName(suggestion) })}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => reject(suggestion)}>
            <XIcon />
            {m.person_not_named({ name: personName(suggestion) })}
          </DropdownMenuItem>
        </>
      )}
      {person && (
        <DropdownMenuItem render={<Link to="/people/$personId" params={{ personId: person.id }} />}>
          <ImagesIcon />
          {name === undefined ? m.face_show_group() : m.face_show_person({ name })}
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={onAsk}>
        {unknown ? <PencilIcon /> : <UserPenIcon />}
        {unknown ? m.person_add_name() : m.person_somebody_else()}
      </DropdownMenuItem>
      {person && (
        <>
          <DropdownMenuItem onClick={() => reject(person)}>
            <UserXIcon />
            {name === undefined ? m.person_not_them() : m.person_not_named({ name })}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => setCover(person)}>
            <ImageIcon />
            {m.person_use_as_cover()}
          </DropdownMenuItem>
        </>
      )}
      <DropdownMenuSeparator />
      {face.drawn && !isCutAway(face) && (
        <DropdownMenuItem onClick={() => onMove(face.id)}>
          <SquareDashedIcon />
          {m.face_frame_move()}
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={dismiss}>
        {face.drawn ? <Trash2Icon /> : <BanIcon />}
        {face.drawn ? m.face_frame_remove() : m.face_not_a_face()}
      </DropdownMenuItem>
    </DropdownMenuContent>
  )
}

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
