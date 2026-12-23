import { useId } from 'react'

import { TextField } from '@/components/text-field'
import { Field, FieldLabel } from '@/components/ui/field'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { NAME_MAX_LENGTH } from '@/lib/names'
import type { GroupChoice } from '@/lib/presets'
import { m } from '@/paraglide/messages'

const KNOWN = 'known:'

/** Chooses one of the groups there are, none, or a new one by its name. */
export function GroupField({
  groups,
  value,
  onChange,
  error,
}: {
  groups: readonly string[]
  value: GroupChoice
  onChange: (value: GroupChoice) => void
  error: string | undefined
}) {
  const id = useId()
  const items = [
    { value: 'none', label: m.preset_group_none() },
    ...groups.map((group) => ({ value: KNOWN + group, label: group })),
    { value: 'new', label: m.preset_group_new() },
  ]
  const choose = (next: string | null) => {
    if (next === 'new') onChange({ kind: 'new', name: '' })
    else if (next?.startsWith(KNOWN)) onChange({ kind: 'known', name: next.slice(KNOWN.length) })
    else onChange({ kind: 'none' })
  }
  return (
    <>
      <Field>
        <FieldLabel htmlFor={id}>{m.preset_group()}</FieldLabel>
        <Select items={items} value={value.kind === 'known' ? KNOWN + value.name : value.kind} onValueChange={choose}>
          <SelectTrigger id={id} className="w-full">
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
      </Field>
      {value.kind === 'new' && (
        <TextField
          label={m.preset_group_name()}
          value={value.name}
          maxLength={NAME_MAX_LENGTH * 2}
          autoFocus
          error={error}
          onChange={(event) => onChange({ kind: 'new', name: event.target.value })}
        />
      )}
    </>
  )
}
