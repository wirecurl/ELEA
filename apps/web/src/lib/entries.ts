import type { LinkProps } from '@tanstack/react-router'
import type { LucideIcon } from 'lucide-react'
import type { KeyboardEvent as ReactKeyboardEvent } from 'react'
import { toast } from 'sonner'

import { isForText, isShortcut } from './shortcuts'

interface Entry {
  key: string
  label: string
  icon: LucideIcon
}

/** Something to do: an item of a menu, or a button of a bar. */
export interface ActionEntry extends Entry {
  /** The keys that do it as well, as `aria-keyshortcuts` names them. */
  shortcut?: string
  /** Why it cannot be done. */
  blocked?: string
  destructive?: boolean
  run: () => void
}

/** A page to go to. */
export interface LinkEntry extends Entry {
  link: LinkProps
}

/** A file to download. */
export interface DownloadEntry extends Entry {
  href: string
}

/** Entries behind another one. */
export interface SubmenuEntry extends Entry {
  /** Whether it cannot be opened right now. */
  busy?: boolean
  groups: EntryGroups
}

/** One of several to choose from, which fill their group; one of them is in effect. */
export interface ChoiceEntry {
  key: string
  label: string
  chosen: boolean
  choose: () => void
}

export type MenuEntry = ActionEntry | LinkEntry | DownloadEntry | SubmenuEntry | ChoiceEntry

/** Entries in groups, which a line sets apart; those without entries are left out. */
export type EntryGroups = readonly EntryGroup[]
export type EntryGroup = readonly MenuEntry[] | { title: string; entries: readonly MenuEntry[] }

export const entriesOf = (group: EntryGroup) => ('title' in group ? group.entries : group)

/**
 * Does what the shortcut among the entries says, or says why it cannot be done; whether there was one. Held, the key does
 * it once.
 */
export function runShortcut(groups: EntryGroups, event: KeyboardEvent | ReactKeyboardEvent): boolean {
  if (isForText(event)) return false
  return groups.flatMap(entriesOf).some((entry) => {
    if ('groups' in entry) return runShortcut(entry.groups, event)
    if (!('run' in entry) || !entry.shortcut || !isShortcut(event, entry.shortcut)) return false
    if (event.repeat) return true
    if (entry.blocked === undefined) entry.run()
    else toast.info(entry.label, { description: entry.blocked })
    return true
  })
}
