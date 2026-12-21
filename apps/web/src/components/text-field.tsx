import { type ComponentProps, type ReactNode, useId } from 'react'

import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'

interface TextFieldProps extends Omit<ComponentProps<typeof Input>, 'id' | 'aria-invalid' | 'aria-describedby'> {
  label: string
  description?: ReactNode
  error?: string
}

/** A labelled input with an optional hint and its validation error, wired up for assistive technology. */
export function TextField({ label, description, error, ...input }: TextFieldProps) {
  const id = useId()
  const descriptionId = description === undefined ? undefined : `${id}-description`
  const errorId = error === undefined ? undefined : `${id}-error`
  const describedBy = [descriptionId, errorId].filter((part) => part !== undefined).join(' ')

  return (
    <Field data-invalid={error !== undefined}>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <Input id={id} aria-invalid={error !== undefined} aria-describedby={describedBy || undefined} {...input} />
      {description !== undefined && <FieldDescription id={descriptionId}>{description}</FieldDescription>}
      {error !== undefined && <FieldError id={errorId}>{error}</FieldError>}
    </Field>
  )
}
