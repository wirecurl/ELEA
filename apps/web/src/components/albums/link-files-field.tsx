import { useId } from 'react'

import { Field, FieldContent, FieldDescription, FieldLabel, FieldLegend, FieldSet } from '@/components/ui/field'
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group'
import { m } from '@/paraglide/messages'

const OPTIONS = [
  { value: 'bare', label: m.link_files_bare, description: m.link_files_bare_description },
  { value: 'originals', label: m.link_files_originals, description: m.link_files_originals_description },
]

/** What the files tell that somebody downloads by a link. */
export function LinkFilesField({
  originals,
  onChange,
}: {
  originals: boolean
  onChange: (originals: boolean) => void
}) {
  const id = useId()
  return (
    <FieldSet>
      <FieldLegend variant="label" className="sr-only">
        {m.link_files()}
      </FieldLegend>
      <RadioGroup value={originals ? 'originals' : 'bare'} onValueChange={(value) => onChange(value === 'originals')}>
        {OPTIONS.map(({ value, label, description }) => (
          <Field key={value} orientation="horizontal">
            <RadioGroupItem value={value} id={`${id}-${value}`} />
            <FieldContent>
              <FieldLabel htmlFor={`${id}-${value}`}>{label()}</FieldLabel>
              <FieldDescription>{description()}</FieldDescription>
            </FieldContent>
          </Field>
        ))}
      </RadioGroup>
    </FieldSet>
  )
}
