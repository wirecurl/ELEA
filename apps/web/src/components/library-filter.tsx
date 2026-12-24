import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { cn } from 'cn'
import { ListFilterIcon, type LucideIcon, UserIcon, UsersIcon } from 'lucide-react'

import { IconButton } from '@/components/icon-button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { librariesQuery } from '@/lib/api/endpoints'
import type { TimelineScope } from '@/lib/api/schema.gen'
import { searchOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

const SHOWN = {
  all: { label: m.library_both, icon: ListFilterIcon },
  personal: { label: m.library_personal, icon: UserIcon },
  shared: { label: m.library_shared, icon: UsersIcon },
} as const satisfies Record<TimelineScope, { label: () => string; icon: LucideIcon }>

const SCOPES = ['all', 'personal', 'shared'] as const satisfies readonly TimelineScope[]

/**
 * A button for the header that tells which libraries the page shows, coloured while one is left out, and lets the user
 * choose. Pages that only follow the choice show it just then, or `always`.
 */
export function LibraryFilter({ scope, always = false }: { scope: TimelineScope; always?: boolean }) {
  const navigate = useNavigate()
  const libraries = useQuery(librariesQuery)
  const restricted = scope !== 'all'
  if (!always && !restricted) return null
  if (!libraries.data?.some((library) => library.kind === 'shared')) return null

  const { label, icon: Icon } = SHOWN[scope]
  return (
    // Where room is short, it gives way to the title, but never while something is left out.
    <div className={cn(!restricted && 'max-lg:group-has-[[data-header-title]]/header:hidden')}>
      <DropdownMenu>
        <DropdownMenuTrigger
          render={
            <IconButton
              label={m.library_filter({ shown: label() })}
              className={cn(restricted && 'text-primary hover:text-primary aria-expanded:text-primary')}
            />
          }
        >
          <Icon />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end" className="w-auto">
          <DropdownMenuRadioGroup
            aria-label={m.scope_label()}
            value={scope}
            onValueChange={(next) => {
              const chosen = SCOPES.find((value) => value === next)
              if (chosen) void navigate({ to: '.', search: searchOf(chosen) })
            }}
          >
            {SCOPES.map((value) => {
              const { label: name, icon: ItemIcon } = SHOWN[value]
              return (
                <DropdownMenuRadioItem key={value} value={value} closeOnClick>
                  <ItemIcon />
                  {name()}
                </DropdownMenuRadioItem>
              )
            })}
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  )
}
