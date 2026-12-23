import { Link } from '@tanstack/react-router'
import { CheckIcon } from 'lucide-react'
import { useId, useState } from 'react'

import { Button } from '@/components/ui/button'
import { Card, CardContent, CardFooter, CardHeader, CardTitle } from '@/components/ui/card'
import { Toggle } from '@/components/ui/toggle'
import type { PersonSummary, SuggestedFaces } from '@/lib/api/schema.gen'
import { usePeopleEdit } from '@/lib/commands/use-people-edit'
import { formatCount } from '@/lib/format'
import { personName, photoCount } from '@/lib/people'
import { m } from '@/paraglide/messages'

import { Face } from './face'

/**
 * Faces that may be a person's. The answer is for those picked, or for all shown while none is; the others wait for
 * an answer of their own.
 */
export function FacesQuestion({ person, suggested }: { person: PersonSummary; suggested: SuggestedFaces }) {
  const edit = usePeopleEdit()
  const title = useId()
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set())
  // Faces answered elsewhere meanwhile are gone from the list, and from the answer.
  const chosen = suggested.faces.filter((face) => picked.has(face.id))
  const faceIds = (chosen.length > 0 ? chosen : suggested.faces).map((face) => face.id)
  const name = personName(person)
  const count = { count: faceIds.length, shown: formatCount(faceIds.length) }
  const answer = (type: 'assignFaces' | 'rejectFaces', message: string) =>
    void edit.run([{ type, personId: person.id, faces: { by: 'ids', faceIds } }], message).then((done) => {
      if (done) setPicked(new Set())
    })
  return (
    <Card role="region" aria-labelledby={title}>
      <CardHeader className="flex items-center gap-4">
        <Link
          to="/people/$personId"
          params={{ personId: person.id }}
          aria-label={name}
          className="rounded-full outline-none focus-visible:ring-3 focus-visible:ring-ring"
        >
          <Face id={person.coverFaceId} className="size-16" />
        </Link>
        <div className="flex min-w-0 flex-col gap-1">
          <CardTitle id={title} className="text-headline break-words">
            {m.people_is_this({ name })}
          </CardTitle>
          <p className="text-sm text-muted-foreground">
            {m.people_suggested_count({ count: suggested.count, shown: formatCount(suggested.count) })}
          </p>
        </div>
      </CardHeader>
      <CardContent>
        <ul className="grid grid-cols-[repeat(auto-fill,minmax(--spacing(20),1fr))] gap-3 sm:grid-cols-[repeat(auto-fill,minmax(--spacing(24),1fr))]">
          {suggested.faces.map((face, index) => {
            const pressed = picked.has(face.id)
            return (
              <li key={face.id}>
                <Toggle
                  aria-label={m.face_number({ number: formatCount(index + 1) })}
                  pressed={pressed}
                  onPressedChange={(next) =>
                    setPicked((current) => {
                      const ids = new Set(current)
                      if (next) ids.add(face.id)
                      else ids.delete(face.id)
                      return ids
                    })
                  }
                  className="relative h-auto w-full rounded-full p-0 aria-pressed:ring-3 aria-pressed:ring-primary"
                >
                  <Face id={face.id} className="w-full" />
                  {pressed && (
                    <span className="absolute right-0 bottom-0 flex size-6 items-center justify-center rounded-full bg-primary text-primary-foreground">
                      <CheckIcon />
                    </span>
                  )}
                </Toggle>
              </li>
            )
          })}
        </ul>
      </CardContent>
      <CardFooter className="flex-wrap gap-2">
        <Button
          disabled={edit.pending}
          onClick={() => answer('assignFaces', m.people_faces_confirmed({ ...count, name }))}
        >
          {chosen.length > 0 ? m.people_yes_some(count) : m.people_yes_all(count)}
        </Button>
        <Button
          variant="outline"
          disabled={edit.pending}
          onClick={() => answer('rejectFaces', m.people_faces_refused({ ...count, name }))}
        >
          {chosen.length > 0 ? m.people_no_some(count) : m.people_no_all(count)}
        </Button>
      </CardFooter>
    </Card>
  )
}

/** Two people who may be one. The one with a name stays, or with more photos. */
export function AlikeQuestion({ one, other }: { one: PersonSummary; other: PersonSummary }) {
  const edit = usePeopleEdit()
  const title = useId()
  const named = (person: PersonSummary) => (person.name == null ? 0 : 1)
  const otherStays = (named(other) - named(one) || other.photoCount - one.photoCount) > 0
  const [kept, merged] = otherStays ? [other, one] : [one, other]
  return (
    <Card role="region" aria-labelledby={title}>
      <CardHeader>
        <CardTitle id={title} className="text-headline">
          {m.people_alike_title()}
        </CardTitle>
      </CardHeader>
      <CardContent>
        <ul className="flex flex-wrap gap-6">
          {[kept, merged].map((person) => (
            <li key={person.id} className="min-w-0">
              <Link
                to="/people/$personId"
                params={{ personId: person.id }}
                className="flex max-w-40 flex-col items-center gap-2 rounded-2xl text-center outline-none focus-visible:ring-3 focus-visible:ring-ring"
              >
                <Face id={person.coverFaceId} className="size-24" />
                <span className="flex w-full min-w-0 flex-col">
                  <span className="truncate font-medium">{personName(person)}</span>
                  <span className="text-sm text-muted-foreground">{photoCount(person)}</span>
                </span>
              </Link>
            </li>
          ))}
        </ul>
      </CardContent>
      <CardFooter className="flex-wrap gap-2">
        <Button
          disabled={edit.pending}
          onClick={() =>
            void edit.run(
              [{ type: 'mergePeople', personId: kept.id, otherIds: [merged.id] }],
              m.person_merged({ name: personName(kept) }),
            )
          }
        >
          {m.people_alike_yes()}
        </Button>
        <Button
          variant="outline"
          disabled={edit.pending}
          onClick={() =>
            void edit.run([{ type: 'keepPeopleApart', personId: kept.id, otherId: merged.id }], m.people_kept_apart())
          }
        >
          {m.people_alike_no()}
        </Button>
      </CardFooter>
    </Card>
  )
}
