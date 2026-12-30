import { useQuery } from '@tanstack/react-query'
import { useId } from 'react'

import { Field, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { librariesQuery } from '@/lib/api/endpoints'
import { m } from '@/paraglide/messages'

export type Target = 'rules' | 'personal' | 'shared'

/** Where new photos go; only who is in the shared library has a choice. */
export function LibraryChoice({ value, onChange }: { value: Target; onChange: (value: Target) => void }) {
  const id = useId()
  const libraries = useQuery(librariesQuery)
  if (!libraries.data?.some(({ kind }) => kind === 'shared')) return null
  const items: { value: Target; label: string }[] = [
    { value: 'rules', label: m.import_library_rules() },
    { value: 'personal', label: m.import_library_personal() },
    { value: 'shared', label: m.import_library_shared() },
  ]
  return (
    <Field>
      <FieldLabel htmlFor={id}>{m.import_library()}</FieldLabel>
      <Select items={items} value={value} onValueChange={(next) => next !== null && onChange(next)}>
        <SelectTrigger id={id} className="w-full sm:w-80">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {items.map((item) => (
            <SelectItem key={item.value} value={item.value}>
              {item.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <FieldDescription>{m.import_library_description()}</FieldDescription>
    </Field>
  )
}
