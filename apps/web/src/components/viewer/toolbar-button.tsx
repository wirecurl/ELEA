import { cn } from 'cn'
import type { ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { shortcutLabel } from '@/lib/shortcuts'

/** A surface floating over a photo, legible on any of them. */
export const GLASS = 'border border-glass-border bg-glass shadow-lg backdrop-blur-xl backdrop-saturate-150'

export const TOOLBAR_BUTTON = 'rounded-full bg-background/40 backdrop-blur-md'

export function ToolbarButton({
  label,
  shortcut,
  pressed,
  className,
  children,
  ...props
}: {
  label: string
  /** The key as `aria-keyshortcuts` names it. */
  shortcut?: string
  pressed?: boolean
  disabled?: boolean
  onClick: () => void
  className?: string
  children: ReactNode
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label={label}
            aria-keyshortcuts={shortcut}
            aria-pressed={pressed}
            className={cn(TOOLBAR_BUTTON, className)}
            {...props}
          />
        }
      >
        {children}
      </TooltipTrigger>
      <TooltipContent>{shortcut ? `${label} (${shortcutLabel(shortcut)})` : label}</TooltipContent>
    </Tooltip>
  )
}
