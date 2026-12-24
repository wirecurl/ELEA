import { CheckIcon, CopyIcon } from 'lucide-react'
import { useId, useState } from 'react'
import { toast } from 'sonner'

import { IconButton } from '@/components/icon-button'
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input-group'
import { m } from '@/paraglide/messages'

/** An address to pass on, with an icon that copies it; `failed` tells what to do where copying is not possible. */
export function CopyField({
  label,
  value,
  hint,
  failed,
}: {
  label: string
  value: string
  hint?: string
  failed: string
}) {
  const id = useId()
  const [copied, setCopied] = useState(false)
  const copy = () =>
    navigator.clipboard.writeText(value).then(
      () => setCopied(true),
      () => toast.error(failed),
    )
  return (
    <Field>
      <FieldLabel htmlFor={id}>{label}</FieldLabel>
      <InputGroup>
        <InputGroupInput
          id={id}
          value={value}
          readOnly
          aria-describedby={hint === undefined ? undefined : `${id}-hint`}
          onFocus={(event) => event.target.select()}
        />
        <InputGroupAddon align="inline-end">
          <IconButton size="icon-sm" label={copied ? m.ui_copied() : m.ui_copy()} onClick={() => void copy()}>
            {copied ? <CheckIcon /> : <CopyIcon />}
          </IconButton>
        </InputGroupAddon>
      </InputGroup>
      {hint !== undefined && <FieldDescription id={`${id}-hint`}>{hint}</FieldDescription>}
    </Field>
  )
}
