import { XIcon } from 'lucide-react'
import { type ReactNode, useEffect } from 'react'

import { formatCount } from '@/lib/format'
import { isTaken, ownsKeys } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

import { ActionButton } from './action-button'
import { BarFrame } from './bar-frame'
import { SelectAllButton } from './select-all'

/**
 * The bar over a grid while assets are picked: how many, a way to put them all back (Escape), and the actions for
 * them. `onKey` gets the other keys pressed on the page outside fields and dialogs.
 */
export function SelectionBar({
  count,
  onClear,
  onKey,
  children,
}: {
  count: number
  onClear: () => void
  onKey?: (event: KeyboardEvent) => void
  children: ReactNode
}) {
  useEffect(() => {
    const listener = (event: KeyboardEvent) => {
      if (isTaken(event) || event.altKey || ownsKeys(event.target)) return
      if (event.key === 'Escape' && !event.ctrlKey && !event.metaKey) {
        event.preventDefault()
        onClear()
      } else {
        onKey?.(event)
      }
    }
    document.addEventListener('keydown', listener)
    return () => document.removeEventListener('keydown', listener)
  }, [onClear, onKey])

  return (
    <BarFrame>
      <ActionButton label={m.selection_clear()} shortcut="Escape" icon={XIcon} onClick={onClear} />
      <span aria-live="polite" className="shrink-0 px-2 text-sm font-medium tabular-nums">
        <span className="max-sm:sr-only">{m.selection_count({ shown: formatCount(count) })}</span>
        <span aria-hidden className="sm:hidden">
          {formatCount(count)}
        </span>
      </span>
      {/* The bar's padding moves inside the scroller, so a pressed button's nudge and its focus ring fit in it. */}
      <div className="-m-1.5 flex items-center gap-0.5 overflow-x-auto p-1.5">
        <SelectAllButton />
        {children}
      </div>
    </BarFrame>
  )
}
