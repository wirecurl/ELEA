import { useMutation, useQueryClient } from '@tanstack/react-query'
import { type FormEvent, useId, useState } from 'react'
import { toast } from 'sonner'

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
import { Field, FieldContent, FieldDescription, FieldLabel, FieldLegend, FieldSet } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Spinner } from '@/components/ui/spinner'
import { leaveSharedLibrary } from '@/lib/api/endpoints'
import type { LeaveKeep } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

const isKeep = (value: unknown): value is LeaveKeep => value === 'everything' || value === 'mine'

/**
 * Leaves the shared library after the user chose which copies to keep. The last member takes everything along
 * and so has nothing to choose.
 */
export function LeaveDialog({
  open,
  onOpenChange,
  name,
  last,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  name: string
  last: boolean
}) {
  const id = useId()
  const queryClient = useQueryClient()
  const [keep, setKeep] = useState<LeaveKeep>('everything')
  const leave = useMutation({
    mutationFn: () => leaveSharedLibrary(keep),
    onSuccess: () => {
      toast.success(last ? m.shared_dissolved() : m.shared_left())
      onOpenChange(false)
    },
    onError: toastError,
    // Leaving changes what the user sees everywhere.
    onSettled: () => queryClient.invalidateQueries(),
  })
  const options: { value: LeaveKeep; label: string; description: string }[] = [
    { value: 'everything', label: m.shared_keep_everything(), description: m.shared_keep_everything_description() },
    { value: 'mine', label: m.shared_keep_mine(), description: m.shared_keep_mine_description() },
  ]

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    leave.mutate()
  }

  return (
    <Dialog open={open} onOpenChange={(next) => leave.isPending || onOpenChange(next)}>
      <DialogContent>
        <form noValidate onSubmit={submit} className="flex flex-col gap-6">
          <DialogHeader>
            <DialogTitle>{m.shared_leave_title({ name })}</DialogTitle>
            <DialogDescription>{last ? m.shared_leave_last() : m.shared_leave_description()}</DialogDescription>
          </DialogHeader>
          {!last && (
            <FieldSet>
              <FieldLegend variant="label">{m.shared_keep()}</FieldLegend>
              <RadioGroup value={keep} onValueChange={(value: unknown) => isKeep(value) && setKeep(value)}>
                {options.map((option) => (
                  <Field key={option.value} orientation="horizontal">
                    <RadioGroupItem value={option.value} id={`${id}-${option.value}`} />
                    <FieldContent>
                      <FieldLabel htmlFor={`${id}-${option.value}`}>{option.label}</FieldLabel>
                      <FieldDescription>{option.description}</FieldDescription>
                    </FieldContent>
                  </Field>
                ))}
              </RadioGroup>
            </FieldSet>
          )}
          <DialogFooter>
            <DialogClose render={<Button variant="outline" disabled={leave.isPending} />}>{m.ui_cancel()}</DialogClose>
            <Button type="submit" variant="destructive" disabled={leave.isPending}>
              {leave.isPending && <Spinner data-icon="inline-start" />}
              {last ? m.shared_dissolve() : m.shared_leave()}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
