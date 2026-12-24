import { cn } from 'cn'
import type { ComponentProps, ReactElement, ReactNode } from 'react'

import { Button, buttonVariants } from '@/components/ui/button'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { shortcutLabel } from '@/lib/shortcuts'

type ButtonProps = ComponentProps<typeof Button>

/**
 * A button that is only an icon, with its name as tooltip. Goes into the `render` of a menu's or popover's trigger like
 * a `Button`. While `blocked` says why it cannot be used, it stays focusable, so the reason can be read.
 */
export function IconButton({
  label,
  shortcut,
  hint = shortcut ? `${label} (${shortcutLabel(shortcut)})` : label,
  blocked,
  side,
  disabled = false,
  focusableWhenDisabled = blocked !== undefined,
  className,
  children,
  ...props
}: Omit<ButtonProps, 'aria-label' | 'aria-keyshortcuts' | 'aria-description' | 'title' | 'className'> & {
  label: string
  /** The key as `aria-keyshortcuts` names it. */
  shortcut?: string
  /** What the tooltip says, if more than the name and the key. */
  hint?: string
  blocked?: string
  /** Where the tooltip shows. */
  side?: ComponentProps<typeof TooltipContent>['side']
  className?: string
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon"
            aria-label={label}
            aria-keyshortcuts={shortcut}
            aria-description={blocked}
            disabled={disabled || blocked !== undefined}
            focusableWhenDisabled={focusableWhenDisabled}
            className={cn('aria-disabled:opacity-50', className)}
            {...props}
          />
        }
      >
        {children}
      </TooltipTrigger>
      <TooltipContent side={side} className={cn(blocked && 'max-w-64 text-pretty')}>
        {blocked ? `${hint}: ${blocked}` : hint}
      </TooltipContent>
    </Tooltip>
  )
}

/** The same for what leads somewhere: `render` is the link, which without an icon lies over a picture. */
export function IconLink({
  label,
  size = 'icon',
  className,
  render,
  children,
}: {
  label: string
  size?: ButtonProps['size']
  className?: string
  render: ReactElement
  children?: ReactNode
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        aria-label={label}
        className={cn(buttonVariants({ variant: 'ghost', size, className }))}
        render={render}
      >
        {children}
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}
