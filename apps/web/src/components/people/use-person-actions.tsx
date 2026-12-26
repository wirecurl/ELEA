import { EyeIcon, EyeOffIcon, ImageIcon, MergeIcon, PencilIcon, PlayIcon, UserXIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { usePinEntries } from '@/components/pins/use-pin-entries'
import { useSlideshow } from '@/components/slideshow/use-slideshow'
import type { PersonSummary } from '@/lib/api/schema.gen'
import { usePeopleEdit } from '@/lib/commands/use-people-edit'
import type { ActionEntry } from '@/lib/entries'
import { personName } from '@/lib/people'
import { m } from '@/paraglide/messages'

import { CoverDialog } from './cover-dialog'
import { PersonDialog } from './person-dialog'

/**
 * What can be done with a person, as the entries of its menus, with the dialogs that ask first; `dialogs` must stay
 * rendered while they are open. `onMerged` follows the person becoming one with another.
 */
export function usePersonActions(
  person: PersonSummary,
  onMerged?: (into: PersonSummary) => void,
): { entries: ActionEntry[]; rename: () => void; dialogs: ReactNode } {
  const edit = usePeopleEdit()
  const pinEntries = usePinEntries()
  const [dialog, setDialog] = useState<{ open: boolean; kind: 'name' | 'merge' | 'cover' }>({
    open: false,
    kind: 'name',
  })
  const slideshow = useSlideshow({ timeline: { view: 'library', scope: 'all', person: person.id } })
  const ask = (kind: 'name' | 'merge' | 'cover') => setDialog({ open: true, kind })
  const onOpenChange = (open: boolean) => setDialog((current) => ({ ...current, open }))
  const { id: personId, name = null, hidden } = person

  const setName = (next: string | null, message: string) =>
    edit.run([{ type: 'renamePerson', personId, name: next }], message, () => [
      { type: 'renamePerson', personId, name },
    ])
  const mergeInto = async (into: PersonSummary) => {
    const done = await edit.run(
      [{ type: 'mergePeople', personId: into.id, otherIds: [personId] }],
      m.person_merged({ name: personName(into) }),
    )
    if (done) onMerged?.(into)
    return done
  }

  const entries: ActionEntry[] = [
    { key: 'slideshow', label: m.slideshow(), icon: PlayIcon, run: () => slideshow.start() },
    ...pinEntries({ kind: 'person', personId }),
    {
      key: 'name',
      label: name === null ? m.person_add_name() : m.person_rename(),
      icon: PencilIcon,
      run: () => ask('name'),
    },
    { key: 'merge', label: m.person_merge(), icon: MergeIcon, run: () => ask('merge') },
    { key: 'cover', label: m.person_cover(), icon: ImageIcon, run: () => ask('cover') },
    ...(name === null
      ? []
      : [
          {
            key: 'unname',
            label: m.person_remove_name(),
            icon: UserXIcon,
            run: () => void setName(null, m.person_name_removed()),
          },
        ]),
    {
      key: 'hide',
      label: hidden ? m.person_show() : m.person_hide(),
      icon: hidden ? EyeIcon : EyeOffIcon,
      run: () =>
        void edit.run(
          [{ type: 'setPersonHidden', personId, hidden: !hidden }],
          hidden ? m.person_shown() : m.person_hidden(),
          () => [{ type: 'setPersonHidden', personId, hidden }],
        ),
    },
  ]

  return {
    entries,
    rename: () => ask('name'),
    dialogs: (
      <>
        {slideshow.dialog}
        <PersonDialog
          open={dialog.open && dialog.kind === 'name'}
          onOpenChange={onOpenChange}
          title={name === null ? m.person_name_title() : m.person_rename_title()}
          submit={m.ui_save()}
          libraryId={person.libraryId}
          except={personId}
          faceId={person.coverFaceId}
          initial={name ?? ''}
          confirms
          onPerson={mergeInto}
          onName={async (next) => next === name || setName(next, m.person_named({ name: next }))}
        />
        <PersonDialog
          open={dialog.open && dialog.kind === 'merge'}
          onOpenChange={onOpenChange}
          title={m.person_merge_title()}
          description={m.person_merge_description()}
          submit={m.person_merge_submit()}
          libraryId={person.libraryId}
          except={personId}
          faceId={person.coverFaceId}
          onPerson={mergeInto}
        />
        <CoverDialog person={person} open={dialog.open && dialog.kind === 'cover'} onOpenChange={onOpenChange} />
      </>
    ),
  }
}
