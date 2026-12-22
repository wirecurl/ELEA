import { cn } from 'cn'
import type { LucideIcon } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { m } from '@/paraglide/messages'

/**
 * An icon button of a toolbar with its label as tooltip. While `blocked` says why it cannot be used, it stays
 * focusable, so the reason can be read.
 */
export function ActionButton({
  label,
  shortcut,
  icon: Icon,
  blocked,
  className,
  onClick,
}: {
  label: string
  /** The key as `aria-keyshortcuts` names it. */
  shortcut?: string
  icon: LucideIcon
  blocked?: string
  className?: string
  onClick: () => void
}) {
  const hint = shortcut ? `${label} (${shortcut === 'Delete' ? m.key_delete() : shortcut})` : label
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label={label}
            aria-description={blocked}
            aria-keyshortcuts={shortcut}
            disabled={blocked !== undefined}
            focusableWhenDisabled
            className={cn('aria-disabled:opacity-50', className)}
            onClick={onClick}
          />
        }
      >
        <Icon />
      </TooltipTrigger>
      <TooltipContent className={cn(blocked && 'max-w-64 text-pretty')}>
        {blocked ? `${hint}: ${blocked}` : hint}
      </TooltipContent>
    </Tooltip>
  )
}
