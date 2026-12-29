import { useState } from 'react'
import { toast } from 'sonner'

import { isTransient } from '@/lib/api/client'
import type { Command, CommandResult } from '@/lib/api/schema.gen'
import { type SendOptions, useBatchedCommand } from '@/lib/commands/use-batched-command'
import { useCommand } from '@/lib/commands/use-command'
import { m } from '@/paraglide/messages'

export interface CorrectOptions extends SendOptions {
  /** Says more below the message, which the answers of the server may decide. */
  description?: string | ((answers: readonly CommandResult[]) => string | undefined)
  /** Hears of the assets that `leaveOut` left out. */
  onLeftOut?: (ids: readonly string[]) => void
}

/**
 * Sends what `make` builds for the ids, says `message` once it is done, which may count the assets it went to or depend on
 * the answers, and tells whether anything changed.
 */
export type Correct = (
  ids: readonly string[],
  make: (assetIds: string[]) => Command,
  message: string | ((count: number, answers: readonly CommandResult[]) => string),
  options?: CorrectOptions,
) => Promise<boolean>

/** Long enough to look at the result before taking it back. */
export const UNDO_MS = 12_000

/**
 * Changes assets and offers to undo it with the command `undoing` makes; what fails shows as a toast. `follow` is what
 * else there is to do for the assets after either, which a change waits for.
 */
export function useUndoable(
  undoing: (commandId: string) => Command,
  follow?: (ids: readonly string[]) => Promise<void>,
): { pending: boolean; correct: Correct } {
  const command = useBatchedCommand()
  const { mutateAsync } = useCommand()
  const [following, setFollowing] = useState(false)

  const undo = async (ids: readonly string[], changes: readonly CommandResult[]) => {
    let undone = false
    for (const { id } of changes) {
      try {
        await mutateAsync(undoing(id))
        undone = true
      } catch (error) {
        // The command has shown why. One that has nothing left to undo does not keep the others back.
        if (isTransient(error)) break
      }
    }
    if (!undone) return
    toast.success(m.correction_undone())
    await follow?.(ids)
  }

  return {
    pending: command.pending || following,
    correct: async (ids, make, message, { description, onLeftOut, ...options } = {}) => {
      const { done, answers, leftOut } = await command.send(ids, make, options)
      if (leftOut.length > 0) onLeftOut?.(leftOut)
      if (done.length === 0) return false
      toast.success(typeof message === 'string' ? message : message(done.length, answers), {
        description: typeof description === 'function' ? description(answers) : description,
        duration: UNDO_MS,
        action: {
          label: m.action_undo(),
          onClick: (event) => {
            // The button goes with its message. Leaving it first gives the focus back to where it was, so the keys of
            // the viewer go on working.
            event.currentTarget.blur()
            void undo(done, answers)
          },
        },
      })
      if (follow) {
        setFollowing(true)
        await follow(done).finally(() => setFollowing(false))
      }
      return true
    },
  }
}

/** Corrects the capture time or the location of assets. */
export const useCorrection = () => useUndoable((commandId) => ({ type: 'undoCorrection', commandId }))
