import { type FormEvent, useState } from 'react'

import { TextField } from '@/components/text-field'
import { Button } from '@/components/ui/button'
import { Dialog, DialogClose, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog'
import { Spinner } from '@/components/ui/spinner'
import type { Preset, PresetRename } from '@/lib/api/schema.gen'
import { NAME_MAX_LENGTH, nameError } from '@/lib/names'
import { chosenGroup, groupChoice, groupError } from '@/lib/presets'
import { m } from '@/paraglide/messages'

import { GroupField } from './group-field'

/** Changes the name and the group of a preset. It stays open while `pending`. */
export function PresetDialog({
  open,
  onOpenChange,
  preset,
  groups,
  pending,
  onSubmit,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  /** Kept by the caller after closing. */
  preset: Preset | undefined
  groups: readonly string[]
  pending: boolean
  onSubmit: (id: string, change: PresetRename) => void
}) {
  return (
    <Dialog open={open} onOpenChange={(next) => pending || onOpenChange(next)}>
      <DialogContent>
        {open && preset && (
          <PresetForm
            preset={preset}
            groups={groups}
            pending={pending}
            onSubmit={(change) => onSubmit(preset.id, change)}
          />
        )}
      </DialogContent>
    </Dialog>
  )
}

function PresetForm({
  preset,
  groups,
  pending,
  onSubmit,
}: {
  preset: Preset
  groups: readonly string[]
  pending: boolean
  onSubmit: (change: PresetRename) => void
}) {
  const [name, setName] = useState(preset.name)
  const [group, setGroup] = useState(() => groupChoice(preset.group))
  const [submitted, setSubmitted] = useState(false)
  const problems = { name: nameError(name), group: groupError(group) }
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSubmitted(true)
    if (problems.name === undefined && problems.group === undefined)
      onSubmit({ name: name.trim(), group: chosenGroup(group) })
  }
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{m.presets_edit_title()}</DialogTitle>
      </DialogHeader>
      <TextField
        label={m.name()}
        value={name}
        maxLength={NAME_MAX_LENGTH * 2}
        autoFocus
        error={submitted ? problems.name : undefined}
        onChange={(event) => setName(event.target.value)}
      />
      <GroupField groups={groups} value={group} onChange={setGroup} error={submitted ? problems.group : undefined} />
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </DialogFooter>
    </form>
  )
}
