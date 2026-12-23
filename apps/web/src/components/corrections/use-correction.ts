import { toast } from 'sonner'

import type { Command, CommandResult } from '@/lib/api/schema.gen'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import { useCommand } from '@/lib/commands/use-command'
import { m } from '@/paraglide/messages'

/** Sends what `make` builds for the ids, says `message` once it is done, and answers whether anything changed. */
export type Correct = (
  ids: readonly string[],
  make: (assetIds: string[]) => Command,
  message: string,
) => Promise<boolean>

/** Long enough to look at the result before taking it back. */
const UNDO_MS = 12_000

/** Changes assets and offers to undo it with the command `undoing` makes; what fails shows as a toast. */
export function useUndoable(undoing: (commandId: string) => Command): { pending: boolean; correct: Correct } {
  const command = useBatchedCommand()
  const { mutateAsync } = useCommand()

  const undo = async (changes: readonly CommandResult[]) => {
    try {
      for (const { id } of changes) await mutateAsync(undoing(id))
      toast.success(m.correction_undone())
    } catch {
      // The command has shown why.
    }
  }

  return {
    pending: command.pending,
    correct: async (ids, make, message) => {
      const { done, answers } = await command.send(ids, make)
      if (done.length === 0) return false
      toast.success(message, {
        duration: UNDO_MS,
        action: {
          label: m.action_undo(),
          onClick: (event) => {
            // The button goes with its message. Leaving it first gives the focus back to where it was, so the keys of
            // the viewer go on working.
            event.currentTarget.blur()
            void undo(answers)
          },
        },
      })
      return true
    },
  }
}

/** Corrects the capture time or the location of assets. */
export const useCorrection = () => useUndoable((commandId) => ({ type: 'undoCorrection', commandId }))
