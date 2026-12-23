import { toast } from 'sonner'

import type { Command } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { useCommand } from './use-command'

const undoEdits = (ids: readonly string[]): Command[] =>
  ids.toReversed().map((commandId) => ({ type: 'undoPeopleEdit', commandId }))

/**
 * Sends changes of people one after another and says so in a toast that undoes them all. A refusal shows as a toast
 * of its own and ends the row; what went through before can still be undone.
 */
export function usePeopleEdit() {
  const { mutateAsync, isPending } = useCommand()

  const send = async (commands: readonly Command[]): Promise<string[]> => {
    const ids: string[] = []
    for (const command of commands) {
      try {
        ids.push((await mutateAsync(command)).id)
      } catch {
        break
      }
    }
    return ids
  }

  /** Answers whether everything went through. `revert` makes the commands that undo those with the given ids. */
  const run = async (
    commands: readonly Command[],
    message: string,
    revert: (ids: readonly string[]) => Command[] = undoEdits,
  ): Promise<boolean> => {
    const ids = await send(commands)
    if (ids.length === 0) return false
    const undo = async () => {
      const commands = revert(ids)
      if ((await send(commands)).length === commands.length) toast.success(m.undo_done())
    }
    toast.success(message, { action: { label: m.action_undo(), onClick: () => void undo() } })
    return ids.length === commands.length
  }

  return { run, pending: isPending }
}
