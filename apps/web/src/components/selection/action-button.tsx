import { cn } from 'cn'
import type { LucideIcon } from 'lucide-react'

import { IconButton } from '@/components/icon-button'

/** An icon button of a toolbar, which stays focusable while it cannot be used. */
export function ActionButton({
  label,
  shortcut,
  icon: Icon,
  blocked,
  inactive = false,
  pressed,
  className,
  onClick,
}: {
  label: string
  /** The key as `aria-keyshortcuts` names it. */
  shortcut?: string
  icon: LucideIcon
  /** Why it cannot be used. */
  blocked?: string
  /** Whether there is nothing for it to do right now. */
  inactive?: boolean
  /** For a button that switches something on and off: whether it is on. */
  pressed?: boolean
  className?: string
  onClick: () => void
}) {
  return (
    <IconButton
      size="icon-lg"
      label={label}
      shortcut={shortcut}
      blocked={blocked}
      aria-pressed={pressed}
      disabled={inactive}
      focusableWhenDisabled
      className={cn('aria-pressed:bg-muted', className)}
      onClick={onClick}
    >
      <Icon />
    </IconButton>
  )
}
