import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon } from 'lucide-react'
import { type FormEvent, useId, useState } from 'react'
import { toast } from 'sonner'

import { Alert, AlertDescription } from '@/components/ui/alert'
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
import { Field, FieldDescription, FieldGroup, FieldLabel, FieldLegend, FieldSet } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { jobQueuesQuery, settingsQuery, updateJobQueue } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { JobQueueName, JobSchedule, JobScheduleUpdate } from '@/lib/api/schema.gen'
import { formatHour } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** When a queue starts by itself. */
export function ScheduleDialog({
  queue,
  name,
  schedule,
  open,
  onOpenChange,
}: {
  queue: JobQueueName
  name: string
  schedule: JobSchedule
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const queryClient = useQueryClient()
  const [generation, setGeneration] = useState(0)
  const change = useMutation({
    mutationFn: async (body: JobScheduleUpdate) => {
      // An answer from before the change must not replace the one that follows it.
      await queryClient.cancelQueries({ queryKey: jobQueuesQuery.queryKey })
      return updateJobQueue(queue, { schedule: body })
    },
    onSuccess: async (queues) => {
      queryClient.setQueryData(jobQueuesQuery.queryKey, queues)
      onOpenChange(false)
      toast.success(m.schedule_saved({ name }))
      // The Backups page has the same switch.
      if (queue === 'snapshots') await queryClient.invalidateQueries({ queryKey: settingsQuery.queryKey })
    },
  })
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => change.isPending || onOpenChange(next)}
      onOpenChangeComplete={(isOpen) => {
        if (isOpen) return
        change.reset()
        setGeneration((value) => value + 1)
      }}
    >
      <DialogContent>
        <ScheduleForm
          key={generation}
          queue={queue}
          name={name}
          schedule={schedule}
          pending={change.isPending}
          error={change.error ?? undefined}
          onSubmit={(body) => change.mutate(body)}
        />
      </DialogContent>
    </Dialog>
  )
}

function ScheduleForm({
  queue,
  name,
  schedule,
  pending,
  error,
  onSubmit,
}: {
  queue: JobQueueName
  name: string
  schedule: JobSchedule
  pending: boolean
  error: Error | undefined
  onSubmit: (body: JobScheduleUpdate) => void
}) {
  const id = useId()
  const [before] = useState(schedule)
  const [enabled, setEnabled] = useState(before.enabled)
  const [at, setAt] = useState(before.at)

  const body: JobScheduleUpdate = {
    enabled: enabled === before.enabled ? undefined : enabled,
    at: at === before.at ? undefined : at,
  }
  const isChanged = Object.values(body).some((value) => value !== undefined)

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    onSubmit(body)
  }
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{m.schedule_of({ name })}</DialogTitle>
        <DialogDescription>
          {queue === 'imports' ? m.schedule_description_imports() : m.schedule_description()}
        </DialogDescription>
      </DialogHeader>
      {error && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{errorMessage(error)}</AlertDescription>
        </Alert>
      )}
      <FieldGroup>
        <Field orientation="horizontal">
          <FieldLabel htmlFor={`${id}-enabled`}>{m.schedule_enabled()}</FieldLabel>
          <Switch id={`${id}-enabled`} checked={enabled} onCheckedChange={setEnabled} />
        </Field>
        <TimeChoice value={at} onChange={setAt} />
      </FieldGroup>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending || !isChanged}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </DialogFooter>
    </form>
  )
}

const twoDigits = (value: number) => String(value).padStart(2, '0')

/** A time `HH:MM`, to five minutes; one set to the minute elsewhere stays among the choices. */
function TimeChoice({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const [hour = '', minute = ''] = value.split(':')
  const hours = Array.from({ length: 24 }, (_, index) => ({ value: twoDigits(index), label: formatHour(index) }))
  const minutes = [...new Set([...Array.from({ length: 12 }, (_, index) => twoDigits(index * 5)), minute])]
    .sort()
    .map((each) => ({ value: each, label: each }))
  return (
    <FieldSet className="gap-3">
      <FieldLegend variant="label">{m.schedule_time()}</FieldLegend>
      <div className="flex gap-2">
        <Part label={m.schedule_hour()} items={hours} value={hour} onChange={(next) => onChange(`${next}:${minute}`)} />
        <Part
          label={m.schedule_minute()}
          items={minutes}
          value={minute}
          onChange={(next) => onChange(`${hour}:${next}`)}
        />
      </div>
      <FieldDescription>{m.schedule_time_hint()}</FieldDescription>
    </FieldSet>
  )
}

function Part({
  label,
  items,
  value,
  onChange,
}: {
  label: string
  items: { value: string; label: string }[]
  value: string
  onChange: (value: string) => void
}) {
  return (
    <Select items={items} value={value} onValueChange={(next) => next !== null && onChange(next)}>
      <SelectTrigger aria-label={label} className="w-28 tabular-nums">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {items.map((item) => (
          <SelectItem key={item.value} value={item.value} className="tabular-nums">
            {item.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}
