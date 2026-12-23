import { EllipsisIcon } from 'lucide-react'
import type { ReactElement, ReactNode } from 'react'

import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import type { ActionEntry, EntryGroups, SubmenuEntry } from '@/lib/entries'
import { m } from '@/paraglide/messages'

import { ActionButton } from './action-button'

/** An entry of the menus as a button of a toolbar; one with entries behind it opens them. */
export function EntryButton({ entry, className }: { entry: ActionEntry | SubmenuEntry; className?: string }) {
  if ('groups' in entry)
    return (
      <MenuButton label={entry.label} groups={entry.groups} className={className}>
        <entry.icon />
      </MenuButton>
    )
  return (
    <ActionButton
      label={entry.label}
      shortcut={entry.shortcut}
      icon={entry.icon}
      blocked={entry.blocked}
      className={className}
      onClick={entry.run}
    />
  )
}

/** Everything else, behind the last button of a toolbar. */
export function MoreButton({
  groups,
  className,
  onOpenChange,
}: {
  groups: EntryGroups
  className?: string
  onOpenChange?: (open: boolean) => void
}) {
  return (
    <MenuButton label={m.menu_more()} groups={groups} className={className} onOpenChange={onOpenChange}>
      <EllipsisIcon />
    </MenuButton>
  )
}

function MenuButton({
  label,
  groups,
  className,
  onOpenChange,
  children,
}: {
  label: string
  groups: EntryGroups
  className?: string
  onOpenChange?: (open: boolean) => void
  children: ReactNode
}): ReactElement {
  return (
    <DropdownMenu onOpenChange={onOpenChange}>
      <Tooltip>
        <TooltipTrigger
          render={
            <DropdownMenuTrigger
              render={<Button variant="ghost" size="icon-lg" aria-label={label} className={className} />}
            />
          }
        >
          {children}
        </TooltipTrigger>
        <TooltipContent>{label}</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end" className={MENU_WIDTH}>
        <MenuEntries kind="dropdown" groups={groups} />
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
