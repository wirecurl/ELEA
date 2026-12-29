import { type FormEvent, useState } from 'react'

import { TextField } from '@/components/text-field'
import { Button } from '@/components/ui/button'
import { Dialog, DialogClose, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Spinner } from '@/components/ui/spinner'
import { NAME_MAX_LENGTH, nameError } from '@/lib/names'
import { m } from '@/paraglide/messages'

/** How names are taken where they are not as those of albums. */
interface NameRules {
  /** What is wrong with a name, if anything. */
  check?: (name: string) => string | undefined
  /** What comes of a name, in words below the field. */
  describe?: (name: string) => string | undefined
  maxLength?: number
}

/**
 * Asks for the name of an album, the shared library or the like, to create or rename it. It stays open while `onSubmit`
 * runs and when it fails, which shows its own message.
 */
export function NameDialog({
  open,
  onOpenChange,
  title,
  submit,
  initial = '',
  onSubmit,
  ...rules
}: NameRules & {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: string
  submit: string
  initial?: string
  onSubmit: (name: string) => Promise<void>
}) {
  const [pending, setPending] = useState(false)
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent>
        {open && (
          <NameForm
            title={title}
            submit={submit}
            initial={initial}
            pending={pending}
            {...rules}
            onSubmit={(name) => {
              setPending(true)
              onSubmit(name)
                .then(() => onOpenChange(false))
                .catch(() => undefined)
                .finally(() => setPending(false))
            }}
          />
        )}
      </DialogContent>
    </Dialog>
  )
}

function NameForm({
  title,
  submit,
  initial,
  pending,
  check = nameError,
  describe,
  maxLength = NAME_MAX_LENGTH,
  onSubmit,
}: NameRules & {
  title: string
  submit: string
  initial: string
  pending: boolean
  onSubmit: (name: string) => void
}) {
  const [name, setName] = useState(initial)
  const [error, setError] = useState<string>()
  const send = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const problem = check(name)
    setError(problem)
    if (problem === undefined) onSubmit(name.trim())
  }
  return (
    <form noValidate onSubmit={send} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
      </DialogHeader>
      <TextField
        label={m.name()}
        value={name}
        maxLength={maxLength * 2}
        autoFocus
        description={describe?.(name.trim())}
        error={error}
        onChange={(event) => {
          setName(event.target.value)
          setError(undefined)
        }}
      />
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
