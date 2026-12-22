import { cn } from 'cn'
import { CheckIcon } from 'lucide-react'

import { Toggle } from '@/components/ui/toggle'
import type { Fact } from '@/lib/duplicates/facts'
import { m } from '@/paraglide/messages'

/**
 * The fields of the two compared assets line by line, the left one's values under the left photo and the right
 * one's under the right. Rows that differ stand out; those that read the same are hidden until asked for, except the
 * one the keep rule decided by, which marks the value it prefers.
 */
export function FactTable({
  facts,
  headings,
  preferred,
  reason,
  showAll,
  onShowAll,
  shown,
}: {
  facts: Fact[]
  headings: [string, string]
  /** The column (0 or 1) of the asset the keep rule prefers, when it is compared. */
  preferred: 0 | 1 | undefined
  /** Why the keep rule prefers it. */
  reason: string
  showAll: boolean
  onShowAll: (showAll: boolean) => void
  /** In flip mode, the column whose photo is shown. */
  shown?: 0 | 1
}) {
  const same = facts.filter((fact) => !fact.differs && !fact.deciding).length
  const rows = showAll ? facts : facts.filter((fact) => fact.differs || fact.deciding)
  const cell = (column: 0 | 1) =>
    cn(
      'min-w-0 px-3 py-1.5 break-words',
      column === 0 ? 'text-right' : 'text-left',
      shown !== undefined && shown !== column && 'opacity-60',
    )

  return (
    <div className="flex flex-col gap-2">
      <table className="w-full table-fixed border-separate border-spacing-y-0.5 text-sm">
        <caption className="sr-only">{m.duplicates_facts_caption()}</caption>
        <colgroup>
          <col />
          <col className="w-24 sm:w-40" />
          <col />
        </colgroup>
        <thead className="sr-only">
          <tr>
            <th scope="col">{headings[0]}</th>
            <th scope="col">{m.duplicates_facts_field()}</th>
            <th scope="col">{headings[1]}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((fact) => (
            <tr
              key={fact.key}
              data-differs={fact.differs ? '' : undefined}
              className="text-muted-foreground data-[differs]:text-foreground [&[data-differs]>td]:bg-muted [&[data-differs]>th]:bg-muted"
            >
              <Value fact={fact} column={0} preferred={preferred} reason={reason} className={cell(0)} />
              <th scope="row" className="px-2 py-1.5 text-center align-top text-xs font-medium text-muted-foreground">
                {fact.label}
                {fact.differs && <span className="sr-only">, {m.duplicates_facts_differs()}</span>}
              </th>
              <Value fact={fact} column={1} preferred={preferred} reason={reason} className={cell(1)} />
            </tr>
          ))}
        </tbody>
      </table>
      {rows.length === 0 && <p className="text-center text-sm text-muted-foreground">{m.duplicates_facts_same()}</p>}
      {same > 0 && (
        <Toggle size="sm" variant="outline" pressed={showAll} onPressedChange={onShowAll} className="self-center">
          {showAll ? m.duplicates_facts_hide_same() : m.duplicates_facts_show_same({ count: same })}
        </Toggle>
      )}
    </div>
  )
}

function Value({
  fact,
  column,
  preferred,
  reason,
  className,
}: {
  fact: Fact
  column: 0 | 1
  preferred: 0 | 1 | undefined
  reason: string
  className: string
}) {
  const value = fact.values[column]
  const detail = fact.details?.[column]
  const marked = fact.deciding && preferred === column
  return (
    <td className={cn(className, column === 0 ? 'rounded-l-lg' : 'rounded-r-lg')}>
      <span
        className={cn(
          'inline-flex max-w-full flex-wrap items-baseline gap-x-1.5',
          column === 0 && 'flex-row-reverse',
          marked && 'font-medium text-primary',
        )}
      >
        <span className={cn('max-w-full tabular-nums', value === undefined && 'text-muted-foreground')}>
          {value ?? '—'}
          {detail && <span className="block text-xs text-muted-foreground">{detail}</span>}
        </span>
        {marked && (
          <span className="inline-flex max-w-full items-center gap-0.5 text-xs">
            <CheckIcon aria-hidden className="size-3.5 self-center" />
            {m.duplicates_preferred({ reason })}
          </span>
        )}
      </span>
    </td>
  )
}
