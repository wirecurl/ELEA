import { toast } from 'sonner'

import type { CommandResult } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { useCommand } from './use-command'

/** Makes the button of a toast that takes back what the commands with `answers` added to an album or took out. */
export function useAlbumUndo() {
  const { mutateAsync } = useCommand()
  return (answers: readonly CommandResult[]) => {
    const undo = async () => {
      for (const { id } of answers.toReversed()) await mutateAsync({ type: 'undoAlbumChange', commandId: id })
      toast.success(m.undo_done())
    }
    // A refusal shows as a toast of its own.
    return { label: m.action_undo(), onClick: () => void undo().catch(() => undefined) }
  }
}
