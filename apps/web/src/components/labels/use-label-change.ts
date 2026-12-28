import { useState } from 'react'
import { toast } from 'sonner'

import { UNDO_MS } from '@/components/corrections/use-correction'
import { assetLabels } from '@/lib/api/endpoints'
import type { AssetLabels, Command } from '@/lib/api/schema.gen'
import { isGone, sendInBatches } from '@/lib/commands/batches'
import { inBatches } from '@/lib/commands/send'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { formatCount } from '@/lib/format'
import { MAX_KEYWORDS } from '@/lib/keywords'
import { areSame, changed, type ChangedLabels, type LabelChange, restoring } from '@/lib/label-changes'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** The stars and keywords of the assets among `ids` that are still there and not in the trash. */
export async function labelsOf(ids: readonly string[]): Promise<AssetLabels[]> {
  let refusal: unknown
  const { answers, failed } = await sendInBatches(ids, (batch) =>
    assetLabels(batch).catch((error: unknown) => {
      if (!isGone(error)) refusal = error
      throw error
    }),
  )
  if (failed.length > 0) throw refusal
  return answers.flat()
}

/** Changes the stars and keywords of assets and offers to give back what each of them had. */
export function useLabelChange() {
  const command = useBatchedCommand()
  const [reading, setReading] = useState(false)

  const read = async (ids: readonly string[]) => {
    setReading(true)
    try {
      return await labelsOf(ids)
    } catch (error) {
      toastError(error)
      return undefined
    } finally {
      setReading(false)
    }
  }

  /** Sends a change and answers what became of the assets as far as the server made it. */
  const make = async (before: readonly AssetLabels[], { rating, add, remove }: LabelChange) => {
    const ids = before.map(({ assetId }) => assetId)
    const steps: { change: LabelChange; command: (assetIds: string[]) => Command }[] = [
      ...(rating === undefined
        ? []
        : [
            {
              change: { rating, add: [], remove: [] },
              command: (assetIds: string[]): Command => ({ type: 'setRating', assetIds, rating }),
            },
          ]),
      ...[
        ...inBatches(remove, MAX_KEYWORDS).map((names) => ({ add: [], remove: names })),
        ...inBatches(add, MAX_KEYWORDS).map((names) => ({ add: names, remove: [] })),
      ].map((change) => ({
        change,
        command: (assetIds: string[]): Command => ({ type: 'changeKeywords', assetIds, ...change }),
      })),
    ]
    const after = new Map(before.map((asset) => [asset.assetId, asset]))
    let complete = true
    for (const step of steps) {
      const { done } = await command.send(ids, step.command)
      for (const id of done) {
        const asset = after.get(id)
        if (asset) after.set(id, changed(asset, step.change))
      }
      if (done.length < ids.length) complete = false
      if (done.length === 0) break
    }
    return { after, complete }
  }

  const undo = async (made: readonly ChangedLabels[]) => {
    const now = await read(made.map(({ before }) => before.assetId))
    if (!now) {
      offer(made)
      return
    }
    const { changes, restored, kept } = restoring(made, now)
    const state = new Map(now.map((asset) => [asset.assetId, asset]))
    for (const { ids, change } of changes) {
      const { after } = await make(
        ids.flatMap((id) => state.get(id) ?? []),
        change,
      )
      for (const [id, asset] of after) state.set(id, asset)
    }
    // What a refusal kept back, of which the commands told, can be tried again.
    const unfinished = made.flatMap(({ before }) => {
      const asset = restored.has(before.assetId) ? state.get(before.assetId) : undefined
      return asset && !areSame(asset, before) ? [{ before, after: asset }] : []
    })
    const back = restored.size - unfinished.length
    const rest = kept.length > 0 ? m.labels_kept({ count: kept.length, shown: formatCount(kept.length) }) : undefined
    if (back > 0) toast.success(m.labels_undone({ count: back, shown: formatCount(back) }), { description: rest })
    else if (rest) toast.warning(rest)
    if (unfinished.length > 0) offer(unfinished)
  }

  const offer = (made: readonly ChangedLabels[], description?: string) =>
    toast.success(m.labels_done({ count: made.length, shown: formatCount(made.length) }), {
      description,
      duration: UNDO_MS,
      action: {
        label: m.action_undo(),
        onClick: (event) => {
          // The keys of the viewer go on working once the focus is back where it was.
          event.currentTarget.blur()
          void undo(made)
        },
      },
    })

  /** Answers whether the change was made everywhere. `onSame` hears that all had it already. */
  const change = async (
    ids: readonly string[],
    wanted: LabelChange,
    onSame: () => void,
    description?: string,
  ): Promise<boolean> => {
    // What they have now, not when the dialog opened: this is what undoing gives back.
    const before = await read(ids)
    if (!before) return false
    const gone = ids.length - before.length
    if (gone > 0) toast.warning(m.batch_gone({ count: gone, shown: formatCount(gone) }))
    if (before.length === 0) return true
    if (before.every((asset) => areSame(changed(asset, wanted), asset))) {
      onSame()
      return true
    }
    const { after, complete } = await make(before, wanted)
    const made = before.flatMap((asset) => {
      const now = after.get(asset.assetId)
      return now && !areSame(now, asset) ? [{ before: asset, after: now }] : []
    })
    if (made.length > 0) offer(made, description)
    return complete
  }

  return {
    pending: command.pending || reading,
    /** Answers whether the change was made everywhere. */
    change: (ids: readonly string[], wanted: LabelChange) => change(ids, wanted, () => toast.success(m.labels_same())),
    /** Gives stars, or with `null` takes them away, which says nothing where there are none. */
    rate: (ids: readonly string[], rating: number | null) => {
      const stars = rating === null ? m.rating_none() : m.rating_stars({ count: rating })
      const onSame = () => {
        if (rating !== null) toast.success(m.labels_same(), { description: stars })
      }
      return change(ids, { rating, add: [], remove: [] }, onSame, stars)
    },
  }
}
