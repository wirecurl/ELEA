import { Link } from '@tanstack/react-router'
import { CheckIcon, EllipsisIcon, ImageIcon, PencilIcon, UserPenIcon, UserXIcon, XIcon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { Face } from '@/components/people/face'
import { PersonDialog } from '@/components/people/person-dialog'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import type { Asset, AssetFace, Command, FacePerson, FaceSelection } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { usePeopleEdit } from '@/lib/commands/use-people-edit'
import { formatCount } from '@/lib/format'
import { personName } from '@/lib/people'
import { uuidv7 } from '@/lib/uuid'
import { m } from '@/paraglide/messages'

/** A photo of a crowd has more faces than anybody wants to name; those nobody knows wait behind a button. */
const UNKNOWN_SHOWN = 3

/** The people an asset shows, for naming, correcting and answering who somebody may be. */
export function Faces({ asset }: { asset: Asset }) {
  const [all, setAll] = useState(false)
  const known = asset.faces.filter((face) => face.person?.name != null || face.suggestion != null)
  const unknown = asset.faces.filter((face) => !known.includes(face))
  const shown = all ? unknown : unknown.slice(0, UNKNOWN_SHOWN)
  return (
    <>
      <ul className="flex flex-col gap-2 pt-1">
        {[...known, ...shown].map((face) => (
          <FaceRow key={face.id} face={face} libraryId={asset.libraryId} />
        ))}
      </ul>
      {unknown.length > shown.length && (
        <Button variant="ghost" size="sm" className="self-start" onClick={() => setAll(true)}>
          {m.faces_more({
            count: unknown.length - shown.length,
            shown: formatCount(unknown.length - shown.length),
          })}
        </Button>
      )}
    </>
  )
}

function FaceRow({ face, libraryId }: { face: AssetFace; libraryId: string }) {
  const edit = usePeopleEdit()
  const cover = useCommand()
  const [asking, setAsking] = useState(false)
  const faces: FaceSelection = { by: 'ids', faceIds: [face.id] }
  const { person, suggestion } = face
  const name = person?.name ?? undefined

  const assign = (to: { id: string; name?: string | null }) =>
    edit.run([{ type: 'assignFaces', personId: to.id, faces }], m.face_assigned({ name: personName(to) }))
  const reject = (from: FacePerson) =>
    void edit.run(
      [{ type: 'rejectFaces', personId: from.id, faces }],
      from.name == null ? m.face_removed() : m.face_not_named({ name: from.name }),
    )
  // A group nobody named yet is named as a whole; a face that is in none, or in the wrong one, on its own.
  const group = person && name === undefined ? person : undefined
  const setName = (next: string) => {
    const command: Command = group
      ? { type: 'renamePerson', personId: group.id, name: next }
      : { type: 'createPerson', personId: uuidv7(), faces, name: next }
    return edit.run(
      [command],
      m.person_named({ name: next }),
      group && (() => [{ type: 'renamePerson', personId: group.id, name: null }]),
    )
  }

  return (
    <li className="flex items-center gap-3">
      <Face id={face.id} className="size-10" />
      <div className="min-w-0 flex-1">
        {person && name !== undefined ? (
          <Link
            to="/people/$personId"
            params={{ personId: person.id }}
            className="line-clamp-2 rounded-sm font-medium break-words outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring"
          >
            {name}
          </Link>
        ) : suggestion ? (
          <span className="line-clamp-2 break-words">{m.people_is_this({ name: personName(suggestion) })}</span>
        ) : (
          <Button variant="ghost" size="sm" className="-ml-3" onClick={() => setAsking(true)}>
            <PencilIcon data-icon="inline-start" />
            {m.person_add_name()}
          </Button>
        )}
      </div>
      {name === undefined && suggestion && (
        <>
          <Button
            variant="outline"
            size="icon"
            disabled={edit.pending}
            aria-label={m.face_yes({ name: personName(suggestion) })}
            onClick={() => void assign(suggestion)}
          >
            <CheckIcon />
          </Button>
          <Button
            variant="outline"
            size="icon"
            disabled={edit.pending}
            aria-label={m.person_not_named({ name: personName(suggestion) })}
            onClick={() => reject(suggestion)}
          >
            <XIcon />
          </Button>
        </>
      )}
      {(person || suggestion) && (
        <DropdownMenu>
          <DropdownMenuTrigger
            render={
              <Button
                variant="ghost"
                size="icon"
                aria-label={m.person_actions({ name: personName(person ?? suggestion ?? {}) })}
              />
            }
          >
            <EllipsisIcon />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="w-56">
            <DropdownMenuItem onClick={() => setAsking(true)}>
              <UserPenIcon />
              {name === undefined ? m.person_add_name() : m.person_somebody_else()}
            </DropdownMenuItem>
            {person && (
              <>
                <DropdownMenuItem onClick={() => reject(person)}>
                  <UserXIcon />
                  {name === undefined ? m.person_not_them() : m.person_not_named({ name })}
                </DropdownMenuItem>
                <DropdownMenuItem
                  onClick={() =>
                    cover.mutate(
                      { type: 'setPersonCover', personId: person.id, faceId: face.id },
                      { onSuccess: () => toast.success(m.person_cover_set()) },
                    )
                  }
                >
                  <ImageIcon />
                  {m.person_use_as_cover()}
                </DropdownMenuItem>
              </>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      <PersonDialog
        open={asking}
        onOpenChange={setAsking}
        title={m.person_name_title()}
        submit={m.ui_save()}
        libraryId={libraryId}
        except={person?.id}
        faceId={face.id}
        confirms={group !== undefined}
        onPerson={(other) =>
          group
            ? edit.run(
                [{ type: 'mergePeople', personId: other.id, otherIds: [group.id] }],
                m.person_merged({ name: personName(other) }),
              )
            : assign(other)
        }
        onName={setName}
      />
    </li>
  )
}
