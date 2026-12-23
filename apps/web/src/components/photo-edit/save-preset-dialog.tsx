import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { type FormEvent, useId, useState } from 'react'
import { toast } from 'sonner'

import { TextField } from '@/components/text-field'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { isNeutral, tidy } from '@/lib/adjustments'
import { createPreset, presetsQuery } from '@/lib/api/endpoints'
import type { Adjustments, PresetCreate } from '@/lib/api/schema.gen'
import { NAME_MAX_LENGTH, nameError } from '@/lib/names'
import { chosenGroup, groupChoice, groupError, groupsOf } from '@/lib/presets'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { GroupField } from './group-field'

/** What is right for one photo only: how it was exposed and the light it was taken in. */
const withoutExposure = (adjustments: Adjustments) =>
  tidy({ ...adjustments, exposure: undefined, temperature: undefined, tint: undefined })

/** Keeps light and colour as a preset of the user. */
export function SavePresetDialog({
  open,
  onOpenChange,
  adjustments,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  adjustments: Adjustments
}) {
  const queryClient = useQueryClient()
  const create = useMutation({
    mutationFn: createPreset,
    onSuccess: (preset) => {
      toast.success(m.preset_saved({ name: preset.name }))
      onOpenChange(false)
    },
    onError: toastError,
    onSettled: () => queryClient.invalidateQueries({ queryKey: presetsQuery.queryKey }),
  })
  return (
    <Dialog open={open} onOpenChange={(next) => create.isPending || onOpenChange(next)}>
      {/* The keys of the editor below are not meant while it is open. */}
      <DialogContent onKeyDown={(event) => event.stopPropagation()}>
        {open && <PresetForm adjustments={adjustments} pending={create.isPending} onSubmit={create.mutate} />}
      </DialogContent>
    </Dialog>
  )
}

function PresetForm({
  adjustments,
  pending,
  onSubmit,
}: {
  adjustments: Adjustments
  pending: boolean
  onSubmit: (preset: PresetCreate) => void
}) {
  const id = useId()
  const groups = groupsOf(useQuery(presetsQuery).data ?? [])
  const [name, setName] = useState('')
  const [group, setGroup] = useState(() => groupChoice(undefined))
  const [submitted, setSubmitted] = useState(false)
  const reduced = withoutExposure(adjustments)
  const [whole, setWhole] = useState(isNeutral(reduced))
  const problems = { name: nameError(name), group: groupError(group) }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSubmitted(true)
    if (problems.name !== undefined || problems.group !== undefined) return
    onSubmit({ name: name.trim(), group: chosenGroup(group), adjustments: whole ? tidy(adjustments) : reduced })
  }
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{m.preset_save_title()}</DialogTitle>
        <DialogDescription>{m.preset_save_description()}</DialogDescription>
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
      <Field orientation="horizontal">
        <FieldContent>
          <FieldLabel htmlFor={id}>{m.preset_with_exposure()}</FieldLabel>
          <FieldDescription>{m.preset_with_exposure_hint()}</FieldDescription>
        </FieldContent>
        <Switch id={id} checked={whole} disabled={isNeutral(reduced)} onCheckedChange={setWhole} />
      </Field>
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
