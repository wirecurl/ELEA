import { EllipsisIcon } from 'lucide-react'
import type { ReactElement, ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuTrigger } from '@/components/ui/context-menu'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { isMenuKey, openContextMenu } from '@/lib/context-menu'
import { m } from '@/paraglide/messages'

import type { PersonAction } from './use-person-actions'

/** A button with what can be done with a person; the caller renders the dialogs. */
export function PersonMenu({ name, items, className }: { name: string; items: PersonAction[]; className?: string }) {
  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={<Button variant="ghost" size="icon" aria-label={m.person_actions({ name })} className={className} />}
      >
        <EllipsisIcon />
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-56">
        {items.map(({ key, label, icon: Icon, run }) => (
          <DropdownMenuItem key={key} onClick={run}>
            <Icon />
            {label}
          </DropdownMenuItem>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** The same as the context menu of `render`, the element that holds the person. */
export function PersonContextMenu({
  items,
  render,
  children,
}: {
  items: PersonAction[]
  render: ReactElement
  children: ReactNode
}) {
  return (
    <ContextMenu>
      <ContextMenuTrigger
        render={render}
        onKeyDown={(event) => {
          if (!isMenuKey(event) || !(event.target instanceof Element)) return
          event.preventDefault()
          openContextMenu(event.target)
        }}
      >
        {children}
      </ContextMenuTrigger>
      <ContextMenuContent className="w-56">
        {items.map(({ key, label, icon: Icon, run }) => (
          <ContextMenuItem key={key} onClick={run}>
            <Icon />
            {label}
          </ContextMenuItem>
        ))}
      </ContextMenuContent>
    </ContextMenu>
  )
}
