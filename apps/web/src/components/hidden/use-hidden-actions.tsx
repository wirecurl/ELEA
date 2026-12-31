import { useQueryClient } from '@tanstack/react-query'
import { EyeIcon, RotateCcwIcon, Trash2Icon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { useAccess } from '@/hooks/use-access'
import { deleteHidden, restoreHidden, trashHidden, unhideAssets } from '@/lib/api/endpoints'
import type { HiddenAsset } from '@/lib/api/schema.gen'
import { sendAndReport } from '@/lib/commands/use-batched-command'
import type { ActionEntry } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { HIDDEN_TOAST } from '@/lib/hidden-area'
import { refetchLibrary } from '@/lib/live-updates'
import { mayDeletePermanently } from '@/lib/permissions'
import { m } from '@/paraglide/messages'

type Counted = (count: { count: number; shown: string }) => string

interface Change {
  ids: readonly string[]
  send: (assetIds: string[]) => Promise<unknown>
  message: Counted
  /** Follows a change that took the assets out of the area, before the area is asked for again. */
  onGone?: () => void
}

interface Question extends Change {
  title: Counted
  description: string
  confirm: string
}

/** What can be done with what the user hides, inside the area; `dialog` must stay rendered. */
export function useHiddenActions() {
  const queryClient = useQueryClient()
  const access = useAccess()
  const [pending, setPending] = useState(false)
  // Kept after closing, so the dialog's text stays while it fades out.
  const [asked, setAsked] = useState<Question>()
  const [asking, setAsking] = useState(false)

  const change = async ({ ids, send, message, onGone }: Change) => {
    // A key held down must not send the same twice.
    if (pending) return
    setPending(true)
    try {
      const { done, failed } = await sendAndReport(ids, send)
      if (done.length > 0) {
        setAsking(false)
        toast.success(message({ count: done.length, shown: formatCount(done.length) }), { id: HIDDEN_TOAST })
        if (failed.length === 0) onGone?.()
      }
      await refetchLibrary(queryClient)
    } finally {
      setPending(false)
    }
  }
  const ask = (question: Question) => {
    setAsked(question)
    setAsking(true)
  }

  /** The entries for the assets; `onGone` follows once they are not in the area any more. */
  const entries = (hidden: readonly HiddenAsset[], onGone: () => void): ActionEntry[] => {
    const assets = hidden.map(({ asset }) => asset)
    const ids = assets.map(({ id }) => id)
    const left = hidden.filter(({ trash }) => !trash).map(({ asset }) => asset)
    const inShared = left.some(({ libraryId }) => libraryId === access?.sharedLibraryId)
    const unhide: ActionEntry = {
      key: 'unhide',
      label: m.action_unhide(),
      icon: EyeIcon,
      run: () => void change({ ids, send: unhideAssets, message: m.unhide_done, onGone }),
    }
    if (left.length > 0) {
      const trash: ActionEntry = {
        key: 'trash',
        label: m.action_trash(),
        icon: Trash2Icon,
        destructive: true,
        run: () =>
          ask({
            ids: left.map(({ id }) => id),
            send: trashHidden,
            message: m.hidden_trashed,
            title: m.trash_confirm_title,
            description: `${inShared ? m.trash_confirm_shared() : m.trash_confirm_personal()} ${m.hidden_trash_stays()}`,
            confirm: m.action_trash(),
          }),
      }
      return [unhide, trash]
    }
    const deletable = access !== undefined && assets.every((asset) => mayDeletePermanently(asset, access))
    return [
      unhide,
      {
        key: 'restore',
        label: m.trash_restore(),
        icon: RotateCcwIcon,
        run: () => void change({ ids, send: restoreHidden, message: m.trash_restored }),
      },
      {
        key: 'delete',
        label: m.trash_delete(),
        icon: Trash2Icon,
        destructive: true,
        blocked: deletable ? undefined : m.trash_delete_forbidden(),
        run: () =>
          ask({
            ids,
            send: deleteHidden,
            message: m.trash_deleted,
            onGone,
            title: m.trash_delete_title,
            description: m.trash_delete_description(),
            confirm: m.trash_delete(),
          }),
      },
    ]
  }

  const count = asked?.ids.length ?? 0
  return {
    entries,
    dialog: (
      <ConfirmDialog
        open={asking}
        onOpenChange={setAsking}
        pending={pending}
        confirmation={
          asked && {
            title: asked.title({ count, shown: formatCount(count) }),
            description: asked.description,
            confirm: asked.confirm,
            destructive: true,
            focusConfirm: true,
          }
        }
        onConfirm={() => asked && void change(asked)}
      />
    ),
  }
}
