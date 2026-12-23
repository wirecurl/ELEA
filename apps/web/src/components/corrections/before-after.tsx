import { ArrowRightIcon } from 'lucide-react'

import { m } from '@/paraglide/messages'

export interface Outcome {
  term: string
  before: string
  after: string
}

/** What a correction will make of the values it changes. */
export function BeforeAfter({ outcomes }: { outcomes: readonly Outcome[] }) {
  return (
    <dl aria-live="polite" className="flex flex-col gap-3 rounded-2xl bg-muted p-4">
      {outcomes.map(({ term, before, after }) => (
        <div key={term} className="flex flex-col gap-0.5">
          <dt className="text-xs font-medium text-muted-foreground">{term}</dt>
          <dd className="flex flex-wrap items-center gap-x-1.5 tabular-nums">
            <span className="text-muted-foreground">{before}</span>
            <ArrowRightIcon role="img" aria-label={m.correction_becomes()} className="size-3.5 shrink-0" />
            <span className="font-medium">{after}</span>
          </dd>
        </div>
      ))}
    </dl>
  )
}
