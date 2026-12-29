import { Progress } from '@/components/ui/progress'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** How far copies are. Screen readers hear of each quarter, not of each copy. */
export function CopiesProgress({ done, total }: { done: number; total: number }) {
  const quarters = Math.floor((done / total) * 4)
  return (
    <span className="mt-1.5 flex items-center gap-3">
      <Progress
        className="flex-1"
        value={Math.round((done / total) * 100)}
        aria-label={m.copies_making({ count: total })}
      />
      <span aria-hidden className="tabular-nums">
        {m.copies_progress({ made: formatCount(done), total: formatCount(total) })}
      </span>
      <span className="sr-only">{quarters > 0 && m.copies_percent({ percent: quarters * 25 })}</span>
    </span>
  )
}
