import { cn } from 'cn'

import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import type { ActionEntry } from '@/lib/entries'
import { shortcutLabel } from '@/lib/shortcuts'

/** A decision about files of guests as a button that says what it does, as phones show no tooltips. */
export function DecisionButton({
  entry: { label, icon: Icon, shortcut, blocked, run },
  className,
}: {
  entry: ActionEntry
  className?: string
}) {
  const hint = blocked ?? (shortcut ? `${label} (${shortcutLabel(shortcut)})` : label)
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="lg"
            aria-description={blocked}
            aria-keyshortcuts={shortcut}
            disabled={blocked !== undefined}
            focusableWhenDisabled
            className={cn('rounded-full aria-disabled:opacity-50', className)}
            onClick={run}
          />
        }
      >
        <Icon data-icon="inline-start" />
        {label}
      </TooltipTrigger>
      <TooltipContent className={cn(blocked && 'max-w-64 text-pretty')}>{hint}</TooltipContent>
    </Tooltip>
  )
}
