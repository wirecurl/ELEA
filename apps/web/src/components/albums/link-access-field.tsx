import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { useId } from 'react'

import { Field, FieldContent, FieldDescription, FieldLabel, FieldLegend, FieldSet } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { guestSummaryQuery, meQuery } from '@/lib/api/endpoints'
import type { LinkAccess } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

const OPTIONS: { value: LinkAccess; label: () => string; description: () => string }[] = [
  { value: 'view', label: m.link_access_view, description: m.link_access_view_description },
  { value: 'viewAndAdd', label: m.link_access_both, description: m.link_access_both_description },
  { value: 'add', label: m.link_access_add, description: m.link_access_add_description },
]

const isAccess = (value: unknown): value is LinkAccess => OPTIONS.some((option) => option.value === value)

/** Says that guests cannot add photos, while no admin allows it on the server. */
export function GuestsDisabled() {
  const disabled = useQuery(guestSummaryQuery).data?.enabled === false
  const isAdmin = useQuery(meQuery).data?.isAdmin ?? false
  if (!disabled) return null
  return (
    <FieldDescription>
      {m.guests_disabled()} {isAdmin && <Link to="/admin/guests">{m.guests_enable_open()}</Link>}
    </FieldDescription>
  )
}

/** What whoever opens a link may do. Adding photos can only be chosen while an admin allows it on the server. */
export function LinkAccessField({
  access,
  saved,
  onChange,
}: {
  access: LinkAccess
  /** What the link allows so far, which it may keep. */
  saved: LinkAccess | undefined
  onChange: (access: LinkAccess) => void
}) {
  const id = useId()
  // Until the answer is there, nothing is said about it.
  const disabled = useQuery(guestSummaryQuery).data?.enabled === false
  return (
    <FieldSet>
      <FieldLegend variant="label">{m.link_access()}</FieldLegend>
      <RadioGroup value={access} onValueChange={(value: unknown) => isAccess(value) && onChange(value)}>
        {OPTIONS.map(({ value, label, description }) => {
          const blocked = disabled && value !== 'view' && value !== saved
          return (
            <Field key={value} orientation="horizontal" data-disabled={blocked}>
              <RadioGroupItem value={value} id={`${id}-${value}`} disabled={blocked} />
              <FieldContent>
                <FieldLabel htmlFor={`${id}-${value}`}>{label()}</FieldLabel>
                <FieldDescription>{description()}</FieldDescription>
              </FieldContent>
            </Field>
          )
        })}
      </RadioGroup>
      <GuestsDisabled />
    </FieldSet>
  )
}
