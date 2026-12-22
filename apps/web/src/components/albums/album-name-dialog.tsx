import { type FormEvent, useState } from 'react'

import { TextField } from '@/components/text-field'
import { Button } from '@/components/ui/button'
import { Dialog, DialogClose, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Spinner } from '@/components/ui/spinner'
import { ALBUM_NAME_MAX_LENGTH, albumNameError } from '@/lib/albums'
import { m } from '@/paraglide/messages'

/**
 * Asks for an album's name, to create or rename it. It stays open while `onSubmit` runs and when it fails, which
 * shows its own message.
 */
export function AlbumNameDialog({
  open,
  onOpenChange,
  title,
  submit,
  initial = '',
  onSubmit,
}: {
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
  onSubmit,
}: {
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
    const problem = albumNameError(name)
    setError(problem)
    if (problem === undefined) onSubmit(name.trim())
  }
  return (
    <form noValidate onSubmit={send} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
      </DialogHeader>
      <TextField
        label={m.album_name()}
        value={name}
        maxLength={ALBUM_NAME_MAX_LENGTH * 2}
        autoFocus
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
