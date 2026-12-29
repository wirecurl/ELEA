import { toast } from 'sonner'

import { UNDO_MS } from '@/components/corrections/use-correction'
import type { Command, PhotoVersion } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import type { EditState } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

const kept = (assetId: string, name: string, { edit, style }: EditState): Command => ({
  type: 'keepPhotoVersion',
  assetId,
  name,
  edit,
  style,
})

/** Gives states of a photo names and takes them away, which changes nothing of what it shows. What fails shows as a toast. */
export function usePhotoVersions(assetId: string) {
  const { mutateAsync, isPending } = useCommand()
  return {
    pending: isPending,
    keep: async (name: string, state: EditState) => {
      await mutateAsync(kept(assetId, name, state))
      toast.success(m.version_kept({ name }))
    },
    rename: async (from: string, to: string) => {
      await mutateAsync({ type: 'renamePhotoVersion', assetId, from, to })
    },
    drop: async ({ name, ...state }: PhotoVersion) => {
      // The toast has said why.
      const isDone = await mutateAsync({ type: 'dropPhotoVersion', assetId, name }).then(
        () => true,
        () => false,
      )
      if (!isDone) return
      toast.success(m.version_dropped({ name }), {
        duration: UNDO_MS,
        action: {
          label: m.action_undo(),
          onClick: (event) => {
            // As with the undo of edits, the keys of the viewer go on working.
            event.currentTarget.blur()
            void mutateAsync(kept(assetId, name, state)).catch(() => undefined)
          },
        },
      })
    },
  }
}
