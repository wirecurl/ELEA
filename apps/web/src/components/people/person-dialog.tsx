import { useQuery } from '@tanstack/react-query'
import { type FormEvent, useState } from 'react'

import { Button } from '@/components/ui/button'
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '@/components/ui/combobox'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldError, FieldLabel } from '@/components/ui/field'
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Spinner } from '@/components/ui/spinner'
import { peopleQuery } from '@/lib/api/endpoints'
import type { PersonSummary } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { nameError } from '@/lib/names'
import { isSameName, namedIn, personName, photoCount } from '@/lib/people'
import { m } from '@/paraglide/messages'

import { Face } from './face'

interface PersonOption {
  value: string
  label: string
  person: PersonSummary
}

export interface PersonDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: string
  description?: string
  submit: string
  /** The library whose people are offered. */
  libraryId: string
  /** A person who is not offered. */
  except?: string
  /** The face it is about. */
  faceId?: string | null
  /** The name to start from. */
  initial?: string
  /** An existing person was picked. Answers whether the dialog can close. */
  onPerson: (person: PersonSummary) => Promise<boolean>
  /** A new name was typed; without it only existing people can be picked. */
  onName?: (name: string) => Promise<boolean>
  /** Asks before taking an existing person even when they were picked from the list, as when two become one. */
  confirms?: boolean
}

/**
 * Asks who somebody is: a person of the library, or a new name. A name somebody has already leads to the question
 * whether it is the same person, so nobody becomes one with another by accident.
 */
export function PersonDialog({ open, onOpenChange, ...props }: PersonDialogProps) {
  const [pending, setPending] = useState(false)
  const answer = (send: () => Promise<boolean>) => {
    setPending(true)
    void send()
      .then((done) => {
        if (done) onOpenChange(false)
      })
      .finally(() => setPending(false))
  }
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent>{open && <PersonForm {...props} pending={pending} answer={answer} />}</DialogContent>
    </Dialog>
  )
}

function PersonForm({
  title,
  description,
  submit,
  libraryId,
  except,
  faceId,
  initial = '',
  onPerson,
  onName,
  confirms = false,
  pending,
  answer,
}: Omit<PersonDialogProps, 'open' | 'onOpenChange'> & {
  pending: boolean
  answer: (send: () => Promise<boolean>) => void
}) {
  const people = useQuery(peopleQuery('all'))
  const options: PersonOption[] = namedIn(people.data?.people ?? [], libraryId, except).map((person) => ({
    value: person.id,
    label: personName(person),
    person,
  }))
  const [text, setText] = useState(initial)
  const [chosen, setChosen] = useState<PersonOption | null>(null)
  const [error, setError] = useState<string>()
  // The people the typed name may mean, once the user has to say.
  const [same, setSame] = useState<PersonSummary[]>()

  const send = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (chosen) {
      if (confirms) setSame([chosen.person])
      else answer(() => onPerson(chosen.person))
      return
    }
    const alike = options.filter((option) => isSameName(option.label, text)).map((option) => option.person)
    const problem = nameError(text) ?? (onName || alike.length > 0 ? undefined : m.person_not_in_list())
    setError(problem)
    if (problem !== undefined) return
    if (alike.length > 0) setSame(alike)
    else if (onName) answer(() => onName(text.trim()))
  }

  if (same) {
    return (
      <div className="flex flex-col gap-6">
        <DialogHeader>
          <DialogTitle>{m.person_same_title({ name: same[0] ? personName(same[0]) : '' })}</DialogTitle>
          <DialogDescription>{m.person_same_description()}</DialogDescription>
        </DialogHeader>
        <ul className="flex flex-col gap-2">
          {same.map((person) => (
            <Item key={person.id} variant="outline" render={<li />}>
              <ItemMedia>
                <Face id={person.coverFaceId} className="size-12" />
              </ItemMedia>
              <ItemContent>
                <ItemTitle className="break-words">{personName(person)}</ItemTitle>
                <ItemDescription>{photoCount(person)}</ItemDescription>
              </ItemContent>
              <ItemActions>
                <Button disabled={pending} onClick={() => answer(() => onPerson(person))}>
                  {pending && <Spinner data-icon="inline-start" />}
                  {m.person_same_yes()}
                </Button>
              </ItemActions>
            </Item>
          ))}
        </ul>
        <DialogFooter>
          <Button variant="outline" disabled={pending} onClick={() => setSame(undefined)}>
            {m.ui_back()}
          </Button>
          {onName && !chosen && (
            <Button variant="outline" disabled={pending} onClick={() => answer(() => onName(text.trim()))}>
              {m.person_same_no()}
            </Button>
          )}
        </DialogFooter>
      </div>
    )
  }

  return (
    <form noValidate onSubmit={send} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
        {description !== undefined && <DialogDescription>{description}</DialogDescription>}
      </DialogHeader>
      <div className="flex items-end gap-4">
        {faceId !== undefined && <Face id={faceId} className="size-16" />}
        <Field data-invalid={error !== undefined || undefined} className="min-w-0 flex-1">
          <FieldLabel htmlFor="person-name">{m.name()}</FieldLabel>
          <Combobox
            items={options}
            value={chosen}
            onValueChange={(option: PersonOption | null) => {
              setChosen(option)
              setError(undefined)
            }}
            inputValue={text}
            onInputValueChange={(next: string, { reason }: { reason: string }) => {
              // Closing the list empties the field of a combobox, but here what was typed is an answer too.
              if (reason !== 'input-change' && reason !== 'item-press') return
              setText(next)
              setError(undefined)
              if (chosen && next !== chosen.label) setChosen(null)
            }}
          >
            <ComboboxInput
              id="person-name"
              autoFocus
              autoComplete="off"
              showTrigger={options.length > 0}
              aria-invalid={error !== undefined || undefined}
              placeholder={onName ? m.person_name_placeholder() : m.person_pick_placeholder()}
            />
            {/* Above the field, where it does not cover the button that saves a name nobody has yet. */}
            <ComboboxContent side="top" className={onName ? 'data-empty:hidden' : undefined}>
              <ComboboxEmpty>{m.person_none_found()}</ComboboxEmpty>
              <ComboboxList>
                {(option: PersonOption) => (
                  <ComboboxItem key={option.value} value={option}>
                    <Face id={option.person.coverFaceId} className="size-7" />
                    <span className="min-w-0 flex-1 truncate">{option.label}</span>
                    <span className="text-xs font-normal text-muted-foreground tabular-nums">
                      {formatCount(option.person.photoCount)}
                    </span>
                  </ComboboxItem>
                )}
              </ComboboxList>
            </ComboboxContent>
          </Combobox>
          {error !== undefined && <FieldError>{error}</FieldError>}
        </Field>
      </div>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending}>
          {pending && <Spinner data-icon="inline-start" />}
          {submit}
        </Button>
      </DialogFooter>
    </form>
  )
}
