import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CheckIcon, CircleAlertIcon, CopyIcon, InfoIcon } from 'lucide-react'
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
import {
  Field,
  FieldContent,
  FieldDescription,
  FieldGroup,
  FieldLabel,
  FieldLegend,
  FieldSet,
} from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import { createInvitation, invitationsQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { InvitationCreated } from '@/lib/api/schema.gen'
import { formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'

type Role = 'member' | 'admin'

const isRole = (value: unknown): value is Role => value === 'member' || value === 'admin'

/** Hours until an invitation expires; the server takes 1 to 720 and defaults to a week. */
const EXPIRY_HOURS = { day: 24, week: 7 * 24, month: 30 * 24 }

/** Creating an invitation, then showing its link once. */
export function InviteDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const queryClient = useQueryClient()
  const [created, setCreated] = useState<InvitationCreated>()

  const mutation = useMutation({
    mutationFn: createInvitation,
    onSuccess: async (invitation) => {
      setCreated(invitation)
      await queryClient.invalidateQueries({ queryKey: invitationsQuery.queryKey })
    },
  })

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => mutation.isPending || onOpenChange(next)}
      onOpenChangeComplete={(isOpen) => {
        if (isOpen) return
        setCreated(undefined)
        mutation.reset()
      }}
    >
      <DialogContent>
        {created ? (
          <CreatedLink invitation={created} />
        ) : (
          <InvitationForm
            pending={mutation.isPending}
            error={mutation.isError ? errorMessage(mutation.error) : undefined}
            onSubmit={(request) => mutation.mutate(request)}
          />
        )}
      </DialogContent>
    </Dialog>
  )
}

function InvitationForm({
  pending,
  error,
  onSubmit,
}: {
  pending: boolean
  error: string | undefined
  onSubmit: (request: { admin: boolean; expiresInHours: number }) => void
}) {
  const id = useId()
  const [role, setRole] = useState<Role>('member')
  const [hours, setHours] = useState(EXPIRY_HOURS.week)
  const expiries = [
    { value: EXPIRY_HOURS.day, label: m.invitation_new_expiry_day() },
    { value: EXPIRY_HOURS.week, label: m.invitation_new_expiry_week() },
    { value: EXPIRY_HOURS.month, label: m.invitation_new_expiry_month() },
  ]
  const roles = [
    { value: 'member', label: m.invitations_member(), description: m.invitation_new_member_description() },
    { value: 'admin', label: m.invitations_admin(), description: m.invitation_new_admin_description() },
  ]

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    onSubmit({ admin: role === 'admin', expiresInHours: hours })
  }

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <DialogHeader>
        <DialogTitle>{m.invitations_create()}</DialogTitle>
        <DialogDescription>{m.invitation_new_description()}</DialogDescription>
      </DialogHeader>
      {error !== undefined && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      )}
      <FieldGroup>
        <FieldSet>
          <FieldLegend variant="label">{m.invitation_new_role()}</FieldLegend>
          <RadioGroup value={role} onValueChange={(value: unknown) => isRole(value) && setRole(value)}>
            {roles.map((option) => (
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
        <Field>
          <FieldLabel htmlFor={`${id}-expiry`}>{m.invitation_new_expiry()}</FieldLabel>
          <Select items={expiries} value={hours} onValueChange={(value) => value !== null && setHours(value)}>
            <SelectTrigger id={`${id}-expiry`} className="w-40">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {expiries.map((expiry) => (
                <SelectItem key={expiry.value} value={expiry.value}>
                  {expiry.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>
      </FieldGroup>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" disabled={pending} />}>{m.ui_cancel()}</DialogClose>
        <Button type="submit" disabled={pending}>
          {pending && <Spinner data-icon="inline-start" />}
          {m.invitation_new_submit()}
        </Button>
      </DialogFooter>
    </form>
  )
}

function CreatedLink({ invitation }: { invitation: InvitationCreated }) {
  const id = useId()
  const [copied, setCopied] = useState(false)

  const copy = () =>
    navigator.clipboard.writeText(invitation.url).then(
      () => setCopied(true),
      () => toast.error(m.invitation_copy_failed()),
    )

  return (
    <>
      <DialogHeader>
        <DialogTitle>{m.invitation_created_title()}</DialogTitle>
      </DialogHeader>
      <Alert>
        <InfoIcon />
        <AlertDescription>
          {m.invitation_created_once({ expires: formatDateTime(invitation.expiresAt) })}
        </AlertDescription>
      </Alert>
      <Field>
        <FieldLabel htmlFor={id}>{m.invitation_link()}</FieldLabel>
        <div className="flex gap-2">
          <Input id={id} value={invitation.url} readOnly onFocus={(event) => event.target.select()} />
          <Button variant="secondary" onClick={() => void copy()}>
            {copied ? <CheckIcon data-icon="inline-start" /> : <CopyIcon data-icon="inline-start" />}
            {copied ? m.invitation_copied() : m.invitation_copy()}
          </Button>
        </div>
      </Field>
      <DialogFooter>
        <DialogClose render={<Button />}>{m.invitation_done()}</DialogClose>
      </DialogFooter>
    </>
  )
}
