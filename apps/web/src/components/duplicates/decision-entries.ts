import { CheckIcon, ColumnsIcon, CopyXIcon, MergeIcon } from 'lucide-react'

import type { ActionEntry, EntryGroups } from '@/lib/entries'
import { m } from '@/paraglide/messages'

import type { useDecision } from './use-decision'

/** What can be done with a group of duplicates, and with one of its assets, as the entries of its context menu. */
export function decisionEntries(
  { pending, canMerge, note, merge, dismiss }: ReturnType<typeof useDecision>,
  {
    compare,
    keep,
    merging,
    dismissing,
  }: {
    /** Opens the comparison, where it is not open already. */
    compare?: () => void
    /** Keeps the asset the menu is of, where it may stay and does not yet. */
    keep?: Pick<ActionEntry, 'run' | 'shortcut'>
    /** The keys that merge and dismiss as well. */
    merging?: string
    dismissing?: string
  },
): EntryGroups {
  if (pending) return []
  return [
    compare ? [{ key: 'compare', label: m.duplicates_compare(), icon: ColumnsIcon, run: compare }] : [],
    keep ? [{ key: 'keep', label: m.duplicates_keep_this(), icon: CheckIcon, ...keep }] : [],
    [
      {
        key: 'merge',
        label: m.duplicates_merge(),
        icon: MergeIcon,
        shortcut: merging,
        blocked: canMerge ? undefined : note,
        run: merge,
      },
      { key: 'dismiss', label: m.duplicates_dismiss(), icon: CopyXIcon, shortcut: dismissing, run: dismiss },
    ],
  ]
}
