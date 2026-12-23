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

import type { ActionEntry, EntryGroups, MenuEntry } from '@/lib/entries'
import { isCutAway } from '@/lib/face-tags'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

import type { FaceActions } from './use-face-actions'

/**
 * The entries of the menu of a face; `onAsk` opens its dialog, `onMove` starts moving a frame somebody
 * drew.
 */
export function faceEntries(
  { face, name, suggestion, assign, reject, setCover, dismiss }: FaceActions,
  { onAsk, onMove }: { onAsk: () => void; onMove: (faceId: string) => void },
): EntryGroups {
  const { person } = face
  const unknown = name === undefined && !suggestion
  const entries: MenuEntry[] = []
  if (suggestion)
    entries.push(
      {
        key: 'yes',
        label: m.face_yes({ name: personName(suggestion) }),
        icon: CheckIcon,
        run: () => void assign(suggestion),
      },
      {
        key: 'no',
        label: m.person_not_named({ name: personName(suggestion) }),
        icon: XIcon,
        run: () => reject(suggestion),
      },
    )
  if (person)
    entries.push({
      key: 'show',
      label: name === undefined ? m.face_show_group() : m.face_show_person({ name }),
      icon: ImagesIcon,
      link: { to: '/people/$personId', params: { personId: person.id } },
    })
  entries.push({
    key: 'name',
    label: unknown ? m.person_add_name() : m.person_somebody_else(),
    icon: unknown ? PencilIcon : UserPenIcon,
    run: onAsk,
  })
  if (person)
    entries.push(
      {
        key: 'not-them',
        label: name === undefined ? m.person_not_them() : m.person_not_named({ name }),
        icon: UserXIcon,
        run: () => reject(person),
      },
      { key: 'cover', label: m.person_use_as_cover(), icon: ImageIcon, run: () => setCover(person) },
    )
  const frame: ActionEntry[] = [
    {
      key: 'dismiss',
      label: face.drawn ? m.face_frame_remove() : m.face_not_a_face(),
      icon: face.drawn ? Trash2Icon : BanIcon,
      run: dismiss,
    },
  ]
  if (face.drawn && !isCutAway(face))
    frame.unshift({ key: 'move', label: m.face_frame_move(), icon: SquareDashedIcon, run: () => onMove(face.id) })
  return [entries, frame]
}
