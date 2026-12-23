import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { cn } from 'cn'

import { LoadError } from '@/components/load-error'
import { FieldError } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { albumPreviewQuery, thumbnailUrl } from '@/lib/api/endpoints'
import type { AlbumRule } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** How many photos meet the criteria and the newest of them, in room that stays the same so the form does not jump. */
export function AlbumRulePreview({
  rule,
  missing,
  invalid,
}: {
  rule: AlbumRule | undefined
  /** What to do while there is no rule, unless the form says so elsewhere. */
  missing: string | undefined
  /** Whether the user tried to go on without. */
  invalid: boolean
}) {
  return (
    <section aria-label={m.smart_preview()} className="flex min-h-22 shrink-0 flex-col justify-end gap-2">
      {rule ? (
        <Matches rule={rule} />
      ) : invalid ? (
        <FieldError>{missing}</FieldError>
      ) : (
        <p className="text-sm text-muted-foreground">{missing}</p>
      )}
    </section>
  )
}

function Matches({ rule }: { rule: AlbumRule }) {
  const preview = useQuery({ ...albumPreviewQuery(rule), placeholderData: keepPreviousData })
  if (preview.isError) return <LoadError error={preview.error} onRetry={() => void preview.refetch()} />
  if (!preview.data) return <Skeleton role="status" aria-label={m.ui_loading()} className="h-22" />
  const { assetCount, assets } = preview.data
  return (
    <>
      <p role="status" className="text-sm font-medium">
        {assetCount === 0
          ? m.smart_preview_none()
          : m.timeline_count({ count: assetCount, shown: formatCount(assetCount) })}
      </p>
      <ul className={cn('grid grid-cols-6 gap-1 sm:grid-cols-12', preview.isPlaceholderData && 'opacity-60')}>
        {assets.map(({ id, thumbhash }, index) => (
          <li
            key={id}
            className={cn('aspect-square overflow-hidden rounded-md bg-muted', index >= 6 && 'max-sm:hidden')}
          >
            <img src={thumbnailUrl(id, thumbhash)} alt="" decoding="async" className="size-full object-cover" />
          </li>
        ))}
      </ul>
    </>
  )
}
