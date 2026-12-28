import { StarIcon } from 'lucide-react'
import { useState } from 'react'

import type { ActionEntry } from '@/lib/entries'
import { m } from '@/paraglide/messages'

import { useLabelChange } from './use-label-change'

/** So many stars for each digit; none takes them away. */
const RATINGS = [null, 1, 2, 3, 4, 5] as const

const entriesFor = (blocked: string | undefined, give: (rating: number | null) => void): ActionEntry[] =>
  RATINGS.map((rating) => ({
    key: `stars-${rating ?? 0}`,
    label: m.rating(),
    icon: StarIcon,
    shortcut: String(rating ?? 0),
    blocked,
    run: () => give(rating),
  }))

/** The digits where nothing gets stars, which say why. */
export const blockedStarKeys = (reason: string) => entriesFor(reason, () => undefined)

/** Runs one after the other, so the last digit pressed counts, whichever answer comes first. */
function queue() {
  let last: Promise<unknown> = Promise.resolve()
  return (run: () => Promise<unknown>) => {
    last = last.then(run, run)
  }
}

/** The digits that give the assets stars and take them away. */
export function useStarKeys(ids: readonly string[]): readonly ActionEntry[] {
  const { rate } = useLabelChange()
  const [inTurn] = useState(queue)
  return entriesFor(undefined, (rating) => {
    if (ids.length > 0) inTurn(() => rate(ids, rating))
  })
}
