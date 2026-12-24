import { NumberField as NumberFieldPrimitive } from '@base-ui/react/number-field'
import { type ReactNode, useId } from 'react'

import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { getLocale } from '@/paraglide/runtime'

import { NumberInput } from './number-input'

interface NumberFieldProps extends Omit<NumberFieldPrimitive.Root.Props, 'id' | 'className' | 'render' | 'locale'> {
  label: string
  description?: ReactNode
  error?: string
  className?: string
}

/** A labelled number input on Base UI's NumberField, laid out like `TextField`. */
export function NumberField({ label, description, error, className, format, ...root }: NumberFieldProps) {
  const id = useId()
  const descriptionId = `${id}-description`
  const errorId = `${id}-error`
  const describedBy = error !== undefined ? errorId : description !== undefined ? descriptionId : undefined

  return (
    <Field data-invalid={error !== undefined}>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <NumberFieldPrimitive.Root id={id} locale={getLocale()} format={{ ...format, useGrouping: false }} {...root}>
        <NumberInput
          render={<Input className={className} />}
          aria-invalid={error !== undefined}
          aria-describedby={describedBy}
        />
      </NumberFieldPrimitive.Root>
      {error !== undefined ? (
        <FieldError id={errorId}>{error}</FieldError>
      ) : (
        description !== undefined && <FieldDescription id={descriptionId}>{description}</FieldDescription>
      )}
    </Field>
  )
}
