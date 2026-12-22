import { useNavigate } from '@tanstack/react-router'

import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import type { TimelineScope, TimelineView } from '@/lib/api/schema.gen'
import { searchOf, VIEW_ROUTES } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

const SCOPES: { value: TimelineScope; label: () => string }[] = [
  { value: 'all', label: m.scope_all },
  { value: 'personal', label: m.scope_personal },
  { value: 'shared', label: m.scope_shared },
]

const isScope = (value: unknown): value is TimelineScope => SCOPES.some((scope) => scope.value === value)

/** Shows both libraries or one of them. */
export function ScopeSwitch({ view, scope }: { view: TimelineView; scope: TimelineScope }) {
  const navigate = useNavigate()
  return (
    <ToggleGroup
      aria-label={m.scope_label()}
      variant="outline"
      size="sm"
      spacing={0}
      value={[scope]}
      onValueChange={([next]: unknown[]) => {
        // Pressing the chosen one again would leave none chosen; the scope stays.
        if (!isScope(next)) return
        void navigate({ to: VIEW_ROUTES[view].list, search: searchOf(next) })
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
