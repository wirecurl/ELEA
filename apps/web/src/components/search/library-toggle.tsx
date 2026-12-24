import { UserIcon, UsersIcon } from 'lucide-react'

import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { SearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'

type Library = NonNullable<SearchOf['scope']>

const LIBRARIES: { value: Library; label: () => string; icon: typeof UserIcon }[] = [
  { value: 'personal', label: m.scope_personal, icon: UserIcon },
  { value: 'shared', label: m.scope_shared, icon: UsersIcon },
]

const isLibrary = (value: unknown): value is Library => LIBRARIES.some((library) => library.value === value)

/** Chooses one of the two libraries; none chosen means both. */
export function LibraryToggle({
  library,
  onChange,
}: {
  library: Library | undefined
  onChange: (library: Library | undefined) => void
}) {
  return (
    <ToggleGroup
      aria-label={m.scope_label()}
      variant="outline"
      size="sm"
      spacing={0}
      value={library ? [library] : []}
      // Pressing the chosen library again leaves none chosen.
      onValueChange={([next]: unknown[]) => onChange(isLibrary(next) ? next : undefined)}
    >
      {LIBRARIES.map(({ value, label, icon: Icon }) => (
        <ToggleGroupItem key={value} value={value}>
          <Icon data-icon="inline-start" />
          {label()}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}
