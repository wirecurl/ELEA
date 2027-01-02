import { Radio } from '@base-ui/react/radio'
import { cn } from 'cn'
import { UsersIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { RadioGroup } from '@/components/ui/radio-group'
import type { MaskSubject } from '@/lib/api/schema.gen'
import { inOrder, letterOf, placeOf } from '@/lib/persons'
import type { Draft, Size } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { CutOut, PersonLetter } from './person-choice'
import type { Somebody } from './use-somebody'

/** The size of a cut-out on the screen, so that a finger finds it. */
const CUT = { width: 44, height: 44 }

/** Chooses whom an improvement is for: all persons of the photo or one of them, each as a cut-out of it. */
export function SomebodyChoice({
  assetId,
  choices,
  chosen,
  draft,
  size,
  disabled,
  onChoose,
}: {
  assetId: string
  choices: readonly Somebody[]
  chosen: MaskSubject | undefined
  draft: Draft
  size: Size
  disabled: boolean
  onChoose: (subject: MaskSubject) => void
}) {
  const all = choices.find(({ person }) => !person)
  const persons = inOrder(
    choices.flatMap(({ person, ...somebody }) => (person ? [{ ...person, ...somebody }] : [])),
    draft,
    size,
  )
  const isBlocked = choices.some(({ isFree }) => !isFree)
  return (
    <div className="flex flex-col gap-1.5 lg:col-span-full">
      <RadioGroup
        aria-label={m.edit_improve_whom()}
        value={chosen ? valueOf(chosen) : ''}
        onValueChange={(value: unknown) => {
          const next = choices.find(({ subject }) => valueOf(subject) === value)
          if (next) onChoose(next.subject)
        }}
        disabled={disabled}
        className="-m-1 flex w-auto gap-2 overflow-x-auto p-1 [scrollbar-width:none] lg:flex-wrap"
      >
        {all && (
          <Entry subject={all.subject} label={m.edit_improve_everyone()} isFree={all.isFree}>
            <span
              className="flex flex-col items-center justify-center gap-0.5 rounded-md bg-muted text-xs font-medium"
              style={CUT}
            >
              <UsersIcon aria-hidden className="size-4" />
              {m.edit_improve_everyone()}
            </span>
          </Entry>
        )}
        {persons.map(({ person: { subject, isFree }, frame }, index) => (
          <Entry
            key={subject.map}
            subject={subject}
            label={m.edit_persons_name({ letter: letterOf(index), place: placeOf(frame, draft, size) })}
            isFree={isFree}
          >
            <CutOut assetId={assetId} frame={frame} draft={draft} size={size} shape={CUT} />
            <PersonLetter index={index} className="absolute bottom-0.5 left-0.5" />
          </Entry>
        ))}
      </RadioGroup>
      {isBlocked && <p className="text-xs text-pretty text-muted-foreground">{m.edit_persons_full()}</p>}
    </div>
  )
}

/** That of everyone is one even where the server found them anew since. */
const valueOf = ({ kind, map }: MaskSubject) => (kind === 'everyone' ? kind : map)

function Entry({
  subject,
  label,
  isFree,
  children,
}: {
  subject: MaskSubject
  label: string
  isFree: boolean
  children: ReactNode
}) {
  return (
    <Radio.Root
      value={valueOf(subject)}
      aria-label={label}
      disabled={!isFree}
      className={cn(
        'relative shrink-0 cursor-pointer rounded-md ring-offset-2 ring-offset-background outline-none',
        'focus-visible:ring-3 focus-visible:ring-ring/60 data-checked:ring-2 data-checked:ring-primary',
        'data-disabled:cursor-default data-disabled:opacity-40',
      )}
    >
      {children}
    </Radio.Root>
  )
}
