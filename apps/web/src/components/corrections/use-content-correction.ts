import { toast } from 'sonner'

import type { PhotoContent } from '@/lib/api/schema.gen'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { m } from '@/paraglide/messages'

import { UNDO_MS } from './use-correction'

interface ContentCorrection {
  content: PhotoContent
  /** Whether the photos show it. */
  belongs: boolean
  /** Whether nothing shows of it, so undoing leaves it. */
  unseen?: boolean
}

/**
 * Says what photos show, one correction after another until one fails, and offers to take back those that went through.
 * `correct` answers with these.
 */
export function useContentCorrection() {
  const command = useBatchedCommand()
  const send = async (ids: readonly string[], { content, belongs }: ContentCorrection) =>
    (await command.send(ids, (assetIds) => ({ type: 'setContent', assetIds, content, belongs }))).done

  return {
    pending: command.pending,
    correct: async (
      ids: readonly string[],
      corrections: readonly ContentCorrection[],
      message: (count: number) => string,
    ): Promise<ContentCorrection[]> => {
      const made: { correction: ContentCorrection; done: string[] }[] = []
      for (const correction of corrections) {
        const done = await send(ids, correction)
        if (done.length === 0) break
        made.push({ correction, done })
      }
      const [first] = made
      if (!first) return []
      const undo = async () => {
        let undone = false
        for (const { correction, done } of made.filter(({ correction }) => !correction.unseen)) {
          undone = (await send(done, { ...correction, belongs: !correction.belongs })).length > 0 || undone
        }
        if (undone) toast.success(m.correction_undone())
      }
      toast.success(message(first.done.length), {
        duration: UNDO_MS,
        action: {
          label: m.action_undo(),
          onClick: (event) => {
            // The keys of the viewer go on working once the focus is back where it was.
            event.currentTarget.blur()
            void undo()
          },
        },
      })
      return made.map(({ correction }) => correction)
    },
  }
}
