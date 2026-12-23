import { useQuery, useQueryClient } from '@tanstack/react-query'
import { UserPenIcon, UserXIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import type { ActionAsset } from '@/components/selection/action-asset'
import { withStacks } from '@/components/selection/stacks'
import { personQuery } from '@/lib/api/endpoints'
import type { Command, FaceSelection } from '@/lib/api/schema.gen'
import type { ActionEntry } from '@/lib/entries'
import { inBatches } from '@/lib/commands/send'
import { usePeopleEdit } from '@/lib/commands/use-people-edit'
import { formatCount } from '@/lib/format'
import { personName } from '@/lib/people'
import type { TimelineOf } from '@/lib/timeline/views'
import { toastError } from '@/lib/toast-error'
import { uuidv7 } from '@/lib/uuid'
import { m } from '@/paraglide/messages'

import { PersonDialog } from './person-dialog'

/**
 * Corrections of the photos in the timeline of a person: they show somebody else, or a certain other person. An asset
 * that stands for a stack stands for all of it. `dialogs` must stay rendered while they are open. In other timelines
 * there is nothing to correct.
 */
export function usePersonPhotos(of: TimelineOf): {
  /** The corrections of these assets; `onDone` follows once they no longer show the person. */
  entries: (assets: readonly ActionAsset[], onDone: () => void) => ActionEntry[]
  dialogs: ReactNode
} {
  const queryClient = useQueryClient()
  const personId = of.person
  const person = useQuery({ ...personQuery(personId ?? ''), enabled: personId !== undefined }).data
  const edit = usePeopleEdit()
  /** Goes on with every photo the assets stand for. */
  const expand = (assets: readonly ActionAsset[], next: (assetIds: string[]) => void) =>
    void withStacks(queryClient, of, assets).then((list) => next(list.map((asset) => asset.id)), toastError)
  const [asked, setAsked] = useState<{ open: boolean; assetIds: readonly string[]; onDone: () => void }>()
  if (!person) return { entries: () => [], dialogs: null }

  /** The person's faces in the photos, in runs one command each can take. */
  const facesIn = (assetIds: readonly string[]): FaceSelection[] =>
    inBatches(assetIds).map((batch) => ({ by: 'photos', personId: person.id, assetIds: batch }))
  const count = (assetIds: readonly string[]) => ({ count: assetIds.length, shown: formatCount(assetIds.length) })
  const give = async (first: (faces: FaceSelection) => Command, to: string, name: string): Promise<boolean> => {
    if (!asked) return false
    const commands = facesIn(asked.assetIds).map((faces, index): Command =>
      index === 0 ? first(faces) : { type: 'assignFaces', personId: to, faces },
    )
    const done = await edit.run(commands, m.person_photos_moved({ ...count(asked.assetIds), name }))
    if (done) asked.onDone()
    return done
  }

  return {
    entries: (assets, onDone) => [
      {
        key: 'reject',
        label: person.name == null ? m.person_not_them() : m.person_not_named({ name: person.name }),
        icon: UserXIcon,
        run: () =>
          expand(assets, (assetIds) => {
            void edit
              .run(
                facesIn(assetIds).map((faces) => ({ type: 'rejectFaces', personId: person.id, faces })),
                m.person_photos_removed(count(assetIds)),
              )
              .then((done) => {
                if (done) onDone()
              })
          }),
      },
      {
        key: 'other',
        label: m.person_somebody_else(),
        icon: UserPenIcon,
        run: () => expand(assets, (assetIds) => setAsked({ open: true, assetIds, onDone })),
      },
    ],
    dialogs: (
      <PersonDialog
        open={asked?.open ?? false}
        onOpenChange={(open) => setAsked((current) => current && { ...current, open })}
        title={m.person_who_title()}
        description={m.person_who_description(count(asked?.assetIds ?? []))}
        submit={m.ui_save()}
        libraryId={person.libraryId}
        except={person.id}
        onPerson={(other) =>
          give((faces) => ({ type: 'assignFaces', personId: other.id, faces }), other.id, personName(other))
        }
        onName={(name) => {
          const id = uuidv7()
          return give((faces) => ({ type: 'createPerson', personId: id, faces, name }), id, name)
        }}
      />
    ),
  }
}
