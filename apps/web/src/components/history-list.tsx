import { CheckIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { Button } from '@/components/ui/button'

/** States of a photo or video that belong together. */
export function HistoryPart({ name, children }: { name: string; children: ReactNode }) {
  return (
    <section aria-label={name} className="flex flex-col gap-1">
      <h3 className="px-2 text-xs font-medium text-muted-foreground">{name}</h3>
      <ol className="flex flex-col">{children}</ol>
    </section>
  )
}

/** A state to go back to. */
export function HistoryState({
  title,
  detail,
  picture,
  current,
  onChoose,
  action,
  children,
}: {
  title: string
  detail?: string
  picture?: ReactNode
  current: boolean
  onChoose: () => void
  /** A button beside it. */
  action?: ReactNode
  children?: ReactNode
}) {
  return (
    <li>
      <div className="flex items-center gap-1">
        <Button
          variant="ghost"
          aria-current={current || undefined}
          onClick={onChoose}
          className="h-auto min-w-0 flex-1 justify-start gap-3 rounded-xl p-2 text-left whitespace-normal aria-[current]:bg-muted"
        >
          {picture}
          <span className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="line-clamp-2 text-sm font-medium text-pretty">{title}</span>
            {detail !== undefined && <span className="text-xs font-normal text-muted-foreground">{detail}</span>}
          </span>
          {current && <CheckIcon className="text-primary" />}
        </Button>
        {action}
      </div>
      {children}
    </li>
  )
}
