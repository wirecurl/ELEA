import { cn } from 'cn'
import type { ComponentProps } from 'react'

import { Badge } from '@/components/ui/badge'

/** A label over a photo, legible on any image. */
export function MediaBadge({ className, ...props }: ComponentProps<typeof Badge>) {
  return (
    <Badge
      className={cn(
        'rounded-sm bg-scrim px-1.5 font-semibold text-scrim-foreground tabular-nums backdrop-blur-sm',
        className,
      )}
      {...props}
    />
  )
}
