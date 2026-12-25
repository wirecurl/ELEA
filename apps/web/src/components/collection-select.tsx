import type { ComponentProps } from 'react'

import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import type { Collection } from '@/lib/api/schema.gen'
import { COLLECTIONS, collectionName } from '@/lib/collections'
import { m } from '@/paraglide/messages'

const ANY = 'any'

/** Narrows to a collection, or to none. */
export function CollectionSelect({
  collection,
  onChange,
  ...trigger
}: {
  collection: Collection | undefined
  onChange: (collection: Collection | undefined) => void
} & Pick<ComponentProps<typeof SelectTrigger>, 'id' | 'size' | 'className' | 'aria-label'>) {
  const items = [
    { value: ANY, label: m.collection_any() },
    ...COLLECTIONS.map((value) => ({ value, label: collectionName(value) })),
  ]
  return (
    <Select
      items={items}
      value={collection ?? ANY}
      onValueChange={(next) => onChange(COLLECTIONS.find((value) => value === next))}
    >
      <SelectTrigger {...trigger}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {items.map(({ value, label }) => (
          <SelectItem key={value} value={value}>
            {label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}
