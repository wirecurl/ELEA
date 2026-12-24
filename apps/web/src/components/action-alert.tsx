import { cn } from 'cn'
import type { ComponentProps, ReactNode } from 'react'

import { Alert, AlertAction } from '@/components/ui/alert'

/** With a button beside the text, or below it where the alert itself is too narrow for both. */
export function ActionAlert({
  action,
  className,
  children,
  ...props
}: ComponentProps<typeof Alert> & { action: ReactNode }) {
  return (
    <div className={cn('@container w-full', className)}>
      <Alert className="has-data-[slot=alert-action]:pr-4 @md:has-data-[slot=alert-action]:pr-40" {...props}>
        {children}
        <AlertAction className="static mt-2 justify-self-start group-has-[>svg]/alert:col-start-2 @md:absolute @md:mt-0">
          {action}
        </AlertAction>
      </Alert>
    </div>
  )
}
