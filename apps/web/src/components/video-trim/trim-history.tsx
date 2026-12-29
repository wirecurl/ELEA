import { useQuery } from '@tanstack/react-query'

import { HistoryPart, HistoryState } from '@/components/history-list'
import { LoadError } from '@/components/load-error'
import { Skeleton } from '@/components/ui/skeleton'
import { trimHistoryQuery } from '@/lib/api/endpoints'
import type { TrimAction, TrimHistoryEntry, VideoTrim } from '@/lib/api/schema.gen'
import { historyDetail } from '@/lib/edit-words'
import { formatTenths } from '@/lib/format'
import { sameTrim, wholeOf } from '@/lib/trim'
import { m } from '@/paraglide/messages'

const ACTIONS: Record<Exclude<TrimAction, 'trimmed'>, () => string> = {
  reset: m.history_reset,
  undone: m.history_undone,
  takenOver: m.history_taken_over,
}

const rangeOf = ({ startMs, endMs }: VideoTrim) =>
  m.history_trimmed({ start: formatTenths(startMs), end: formatTenths(endMs) })

const titleOf = ({ action, trim }: TrimHistoryEntry) =>
  [...(action === 'trimmed' ? [] : [ACTIONS[action]()]), ...(trim ? [rangeOf(trim)] : [])].join(': ')

/** Every trim the video ever had, the newest first, and all of it as the last. */
export function TrimHistory({
  assetId,
  durationMs,
  part,
  onChoose,
}: {
  assetId: string
  durationMs: number
  /** What is chosen now. */
  part: VideoTrim
  onChoose: (part: VideoTrim) => void
}) {
  const history = useQuery(trimHistoryQuery(assetId))
  if (history.isError) return <LoadError error={history.error} onRetry={() => void history.refetch()} />
  if (history.isPending) return <Skeleton role="status" aria-label={m.ui_loading()} className="h-32" />
  const whole = wholeOf(durationMs)
  const states = [
    { key: 'original', title: m.history_original(), detail: undefined, trim: whole },
    ...history.data.entries.map((entry) => ({
      key: String(entry.id),
      title: titleOf(entry),
      detail: historyDetail(entry),
      trim: entry.trim ?? whole,
    })),
  ].toReversed()
  // The same part may have been chosen more than once.
  const current = states.find(({ trim }) => sameTrim(trim, part))?.key
  return (
    <HistoryPart name={m.history_saved()}>
      {states.map(({ key, title, detail, trim }) => (
        <HistoryState
          key={key}
          title={title}
          detail={detail}
          current={key === current}
          onChoose={() => onChoose(trim)}
        />
      ))}
    </HistoryPart>
  )
}
