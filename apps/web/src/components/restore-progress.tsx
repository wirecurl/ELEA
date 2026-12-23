import { Item, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Progress } from '@/components/ui/progress'
import { Spinner } from '@/components/ui/spinner'
import type { Restore } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

function step({ state, checked, toCheck }: Restore): string {
  if (state === 'checking') {
    return toCheck > 0
      ? m.restore_checking_of({ checked: formatCount(checked), total: formatCount(toCheck) })
      : m.restore_checking()
  }
  if (state === 'saving') return m.restore_saving()
  if (state === 'switching') return m.restore_switching()
  return m.restore_reading()
}

/** How far the restore that runs has come. */
export function RestoreProgress({ restore, title, hint }: { restore: Restore; title: string; hint: string }) {
  const shown = step(restore)
  const checking = restore.state === 'checking' && restore.toCheck > 0
  return (
    <Item className="p-0">
      <ItemMedia variant="icon">
        <Spinner />
      </ItemMedia>
      <ItemContent>
        <ItemTitle>{title}</ItemTitle>
        {/* The count would interrupt a screen reader with every file, so only the steps are announced. */}
        <p role="status" className="sr-only">
          {step({ ...restore, toCheck: 0 })}
        </p>
        <p aria-hidden className="text-sm text-muted-foreground tabular-nums">
          {shown}
        </p>
        <Progress value={checking ? (restore.checked / restore.toCheck) * 100 : null} aria-label={shown} />
        <ItemDescription className="line-clamp-none">{hint}</ItemDescription>
      </ItemContent>
    </Item>
  )
}
