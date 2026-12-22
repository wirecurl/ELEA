import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { TimelineScope } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

const SCOPES: { value: TimelineScope; label: () => string }[] = [
  { value: 'all', label: m.scope_all },
  { value: 'personal', label: m.scope_personal },
  { value: 'shared', label: m.scope_shared },
]

const isScope = (value: unknown): value is TimelineScope => SCOPES.some((scope) => scope.value === value)

/** Chooses both libraries or one of them. */
export function ScopeSwitch({ scope, onChange }: { scope: TimelineScope; onChange: (scope: TimelineScope) => void }) {
  return (
    <ToggleGroup
      aria-label={m.scope_label()}
      variant="outline"
      size="sm"
      spacing={0}
      value={[scope]}
      onValueChange={([next]: unknown[]) => {
        // Pressing the chosen one again would leave none chosen; the scope stays.
        if (isScope(next)) onChange(next)
      }}
    >
      {SCOPES.map(({ value, label }) => (
        <ToggleGroupItem key={value} value={value}>
          {label()}
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  )
}
