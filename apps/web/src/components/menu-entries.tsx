import { Link } from '@tanstack/react-router'
import type { ReactNode } from 'react'

import {
  ContextMenuGroup,
  ContextMenuItem,
  ContextMenuLabel,
  ContextMenuSeparator,
  ContextMenuShortcut,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
} from '@/components/ui/context-menu'
import {
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
} from '@/components/ui/dropdown-menu'
import { entriesOf, type EntryGroups, type MenuEntry } from '@/lib/entries'
import { shortcutLabel } from '@/lib/shortcuts'

const PARTS = {
  context: {
    Group: ContextMenuGroup,
    Item: ContextMenuItem,
    Label: ContextMenuLabel,
    Separator: ContextMenuSeparator,
    Shortcut: ContextMenuShortcut,
    Sub: ContextMenuSub,
    SubContent: ContextMenuSubContent,
    SubTrigger: ContextMenuSubTrigger,
  },
  dropdown: {
    Group: DropdownMenuGroup,
    Item: DropdownMenuItem,
    Label: DropdownMenuLabel,
    Separator: DropdownMenuSeparator,
    Shortcut: DropdownMenuShortcut,
    Sub: DropdownMenuSub,
    SubContent: DropdownMenuSubContent,
    SubTrigger: DropdownMenuSubTrigger,
  },
}

type Kind = keyof typeof PARTS

/** As wide as its entries, within limits. */
export const MENU_WIDTH = 'w-auto max-w-80 min-w-56'

/** The entries as the items of a context or dropdown menu. */
export function MenuEntries({ kind, groups }: { kind: Kind; groups: EntryGroups }) {
  const { Group, Label, Separator } = PARTS[kind]
  return groups
    .filter((group) => entriesOf(group).length > 0)
    .map((group, index) => (
      <Group key={entriesOf(group)[0]?.key}>
        {index > 0 && <Separator />}
        {'title' in group && <Label>{group.title}</Label>}
        {entriesOf(group).map((entry) => (
          <MenuItem key={entry.key} kind={kind} entry={entry} />
        ))}
      </Group>
    ))
}

function MenuItem({ kind, entry }: { kind: Kind; entry: MenuEntry }): ReactNode {
  const { Item, Shortcut, Sub, SubContent, SubTrigger } = PARTS[kind]
  const Icon = entry.icon
  if ('groups' in entry)
    return (
      <Sub>
        <SubTrigger disabled={entry.busy}>
          <Icon />
          {entry.label}
        </SubTrigger>
        <SubContent className={MENU_WIDTH}>
          <MenuEntries kind={kind} groups={entry.groups} />
        </SubContent>
      </Sub>
    )
  if ('href' in entry || 'link' in entry)
    return (
      <Item render={'link' in entry ? <Link {...entry.link} /> : <a href={entry.href} download />}>
        <Icon />
        <span className="truncate">{entry.label}</span>
      </Item>
    )
  return (
    <Item
      variant={entry.destructive ? 'destructive' : 'default'}
      disabled={entry.blocked !== undefined}
      aria-keyshortcuts={entry.shortcut}
      onClick={entry.run}
    >
      <Icon />
      <span className="flex min-w-0 flex-col">
        <span className="truncate">{entry.label}</span>
        {entry.blocked !== undefined && <span className="text-xs font-normal text-pretty">{entry.blocked}</span>}
      </span>
      {/* Read out as aria-keyshortcuts, it is not part of the name. Phones have no keys to press. */}
      {entry.shortcut && (
        <Shortcut aria-hidden className="pointer-coarse:hidden">
          {shortcutLabel(entry.shortcut)}
        </Shortcut>
      )}
    </Item>
  )
}
