import { useQueryClient } from '@tanstack/react-query'
import { Trash2Icon } from 'lucide-react'
import { type ReactNode, useRef, useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { useAccess } from '@/hooks/use-access'
import { trashQuery } from '@/lib/api/endpoints'
import { useBatchedCommand } from '@/lib/commands/use-batched-command'
import type { ActionEntry } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { mayDeletePermanently } from '@/lib/permissions'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** What is in the trash: what the user may delete for good, and how much of the others stays. */
interface Content {
  ids: string[]
  kept: number
}

/**
 * Deletes everything in the trash for good that the user may, after saying how much that is. Only what was there then
 * goes, not what arrives while the question is open. `dialog` must stay rendered.
 */
export function useEmptyTrash(): { entry: ActionEntry; dialog: ReactNode } {
  const queryClient = useQueryClient()
  const access = useAccess()
  const command = useBatchedCommand()
  const [open, setOpen] = useState(false)
  const [content, setContent] = useState<Content>()
  const asked = useRef(0)

  const ask = async () => {
    if (!access) return
    asked.current += 1
    const question = asked.current
    setContent(undefined)
    setOpen(true)
    try {
      const { pages } = await queryClient.fetchInfiniteQuery({
        ...trashQuery(),
        queryKey: ['trash', 'content'],
        pages: Infinity,
        staleTime: 0,
        gcTime: 0,
      })
      // Closed meanwhile, or asked again.
      if (asked.current !== question) return
      const assets = pages.flatMap((page) => page.assets.map(({ asset }) => asset))
      const ids = assets.filter((asset) => mayDeletePermanently(asset, access)).map(({ id }) => id)
      setContent({ ids, kept: assets.length - ids.length })
      if (ids.length > 0) return
      setOpen(false)
      toast.info(assets.length === 0 ? m.trash_empty_title() : m.trash_delete_forbidden())
    } catch (error) {
      if (asked.current !== question) return
      setOpen(false)
      toastError(error)
    }
  }
  const empty = async (ids: readonly string[]) => {
    const { done } = await command.send(ids, (assetIds) => ({ type: 'deletePermanently', assetIds }))
    // What failed is another question; the trash may hold something else by now.
    setOpen(false)
    if (done.length > 0) toast.success(m.trash_deleted({ count: done.length, shown: formatCount(done.length) }))
  }

  return {
    entry: { key: 'empty-trash', label: m.trash_clear(), icon: Trash2Icon, destructive: true, run: () => void ask() },
    dialog: (
      <ConfirmDialog
        open={open}
        onOpenChange={(next) => {
          setOpen(next)
          if (!next) asked.current += 1
        }}
        waiting={!content}
        pending={command.pending}
        confirmation={{
          title: m.trash_clear_title(),
          description: content
            ? [
                m.trash_clear_description({ count: content.ids.length, shown: formatCount(content.ids.length) }),
                content.kept > 0 && m.trash_clear_kept({ count: content.kept, shown: formatCount(content.kept) }),
              ]
                .filter(Boolean)
                .join(' ')
            : m.trash_clear_counting(),
          confirm: m.trash_delete(),
          destructive: true,
        }}
        onConfirm={() => content && void empty(content.ids)}
      />
    ),
  }
}
