import { cn } from 'cn'
import type { ReactNode } from 'react'

import { IconButton } from '@/components/icon-button'

/** A surface floating over a photo, legible on any of them. */
export const GLASS = 'border border-glass-border bg-glass shadow-lg backdrop-blur-xl backdrop-saturate-150'

export const TOOLBAR_BUTTON = 'rounded-full bg-background/40 backdrop-blur-md'

export function ToolbarButton({
  pressed,
  className,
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
  return <IconButton size="icon-lg" aria-pressed={pressed} className={cn(TOOLBAR_BUTTON, className)} {...props} />
}
