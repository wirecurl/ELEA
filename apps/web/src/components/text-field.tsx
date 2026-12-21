import { type ComponentProps, type ReactNode, useId } from 'react'

import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'

interface TextFieldProps extends Omit<ComponentProps<typeof Input>, 'id' | 'aria-invalid' | 'aria-describedby'> {
  label: string
  description?: ReactNode
  error?: string
}

/** A labelled input with an optional hint, which its validation error replaces while there is one. */
export function TextField({ label, description, error, ...input }: TextFieldProps) {
  const id = useId()
  const descriptionId = `${id}-description`
  const errorId = `${id}-error`
  const describedBy = error !== undefined ? errorId : description !== undefined ? descriptionId : undefined

  return (
    <Field data-invalid={error !== undefined}>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <Input id={id} aria-invalid={error !== undefined} aria-describedby={describedBy} {...input} />
      {error !== undefined ? (
        <FieldError id={errorId}>{error}</FieldError>
      ) : (
        description !== undefined && <FieldDescription id={descriptionId}>{description}</FieldDescription>
      )}
    </Field>
  )
}
