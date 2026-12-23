import { XIcon } from 'lucide-react'
import { type ReactNode, useEffect } from 'react'

import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { formatCount } from '@/lib/format'
import { ownsKeys, shortcutLabel } from '@/lib/shortcuts'
import { m } from '@/paraglide/messages'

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
      if (event.defaultPrevented || event.altKey || ownsKeys(event.target)) return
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
    <div
      data-selection-bar
      className="pointer-events-none fixed inset-x-0 bottom-0 z-40 flex justify-center px-3 pb-[max(--spacing(3),env(safe-area-inset-bottom))] md:pb-6"
    >
      <div
        role="toolbar"
        aria-label={m.selection_label()}
        className="pointer-events-auto flex max-w-full items-center gap-0.5 rounded-full border bg-popover/95 p-1.5 text-popover-foreground shadow-lg backdrop-blur-xl motion-safe:animate-in motion-safe:fade-in-0 motion-safe:slide-in-from-bottom-4"
      >
        <Tooltip>
          <TooltipTrigger
            render={
              <Button
                variant="ghost"
                size="icon-lg"
                aria-label={m.selection_clear()}
                aria-keyshortcuts="Escape"
                onClick={onClear}
              />
            }
          >
            <XIcon />
          </TooltipTrigger>
          <TooltipContent>{`${m.selection_clear()} (${shortcutLabel('Escape')})`}</TooltipContent>
        </Tooltip>
        <span aria-live="polite" className="shrink-0 px-2 text-sm font-medium tabular-nums">
          <span className="max-sm:sr-only">{m.selection_count({ shown: formatCount(count) })}</span>
          <span aria-hidden className="sm:hidden">
            {formatCount(count)}
          </span>
        </span>
        {/* The bar's padding moves inside the scroller, so a pressed button's nudge and its focus ring fit in it. */}
        <div className="-m-1.5 flex items-center gap-0.5 overflow-x-auto p-1.5">{children}</div>
      </div>
    </div>
  )
}
