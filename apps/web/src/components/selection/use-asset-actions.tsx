import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'

import { AddToAlbumDialog } from '@/components/albums/add-to-album-dialog'
import { useAddToAlbum } from '@/components/albums/use-add-to-album'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { useAccess } from '@/hooks/use-access'
import { moveAssets, timelineStackQuery } from '@/lib/api/endpoints'
import type { Album, LibraryKind } from '@/lib/api/schema.gen'
import { sendInBatches } from '@/lib/commands/batches'
import { reportPartial, useBatchedCommand } from '@/lib/commands/use-batched-command'
import { formatCount } from '@/lib/format'
import { type MoveBlock, moveBlock } from '@/lib/permissions'
import type { TimelineOf } from '@/lib/timeline/views'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import type { ActionAsset, AssetChange } from './asset-actions'

const BLOCKS: Record<MoveBlock, () => string> = {
  no_shared_library: m.move_no_shared_library,
  already_there: m.move_already_there,
  not_contributor: m.move_not_contributor,
}

/**
 * Favourite, add to an album, archive, move between the libraries and trash, for one asset or a selection, with the
 * dialogs that ask first; `dialogs` must stay rendered while they are open. `onDone` follows a change that may take
 * the assets out of where they are shown.
 *
 * With `stacks`, an asset that stands for a stack in that timeline is archived, moved and trashed with every
 * asset of the stack the timeline shows, so the stack goes as one; favourites and albums take only the asset shown.
 */
export function useAssetActions({
  assets,
  stacks,
  onDone,
}: {
  assets: readonly ActionAsset[]
  stacks?: TimelineOf
  onDone: (change: AssetChange) => void
}) {
  const queryClient = useQueryClient()
  const access = useAccess()
  const command = useBatchedCommand()
  const albums = useAddToAlbum()
  const [album, setAlbum] = useState<{ open: boolean; create: boolean }>({ open: false, create: false })
  // The assets the trash dialog asks about, kept while it is open even if a live update takes them from the view.
  const [trash, setTrash] = useState<{ open: boolean; assets: readonly ActionAsset[] }>({ open: false, assets: [] })
  const ids = assets.map((asset) => asset.id)
  const count = assets.length
  const standsForStack = (asset: ActionAsset) => stacks !== undefined && asset.stack != null && asset.stack.size > 1
  /** The assets with every asset of the stacks they stand for, as the view shows them now. */
  const withStacks = async (list: readonly ActionAsset[]): Promise<string[]> => {
    if (!stacks || !list.some(standsForStack)) return list.map((asset) => asset.id)
    const expanded = await Promise.all(
      list.map(async (asset) =>
        asset.stack && standsForStack(asset)
          ? (await queryClient.fetchQuery(timelineStackQuery(stacks, asset.stack.id))).assets.map((member) => member.id)
          : [asset.id],
      ),
    )
    return [...new Set(expanded.flat())]
  }
  const trashConfirmation = (list: readonly ActionAsset[]) => {
    const total = list.reduce((sum, asset) => sum + (standsForStack(asset) ? (asset.stack?.size ?? 1) : 1), 0)
    const inShared =
      access?.sharedLibraryId !== undefined && list.some((asset) => asset.libraryId === access.sharedLibraryId)
    return {
      title: m.trash_confirm_title({ count: total, shown: formatCount(total) }),
      description: [
        list.some(standsForStack) && m.trash_confirm_stacks(),
        inShared ? m.trash_confirm_shared() : m.trash_confirm_personal(),
      ]
        .filter(Boolean)
        .join(' '),
      confirm: m.action_trash(),
      destructive: true,
    }
  }
  const allFavourites = count > 0 && assets.every((asset) => asset.favourite)
  const allArchived = count > 0 && assets.every((asset) => asset.archived)

  const move = useMutation({
    mutationFn: async (target: LibraryKind) => {
      const assetIds = await withStacks(assets)
      const result = await sendInBatches(assetIds, (batch) =>
        moveAssets({ assetIds: batch, target }).catch((error: unknown) => {
          toastError(error)
          throw error
        }),
      )
      reportPartial(result)
      return result
    },
    onSuccess: ({ done, failed }, target) => {
      const moved = done.length
      if (moved > 0) {
        toast.success(
          target === 'shared'
            ? m.move_done_shared({ count: moved, shown: formatCount(moved) })
            : m.move_done_personal({ count: moved, shown: formatCount(moved) }),
        )
      }
      if (failed.length === 0) onDone('moved')
    },
    onError: toastError,
    onSettled: () =>
      Promise.all(
        [['timeline'], ['albums'], ['assets']].map((queryKey) => queryClient.invalidateQueries({ queryKey })),
      ),
  })
  /** Sends a command for the selection with its stacks, once their assets are known. */
  const [expanding, setExpanding] = useState(false)
  const forStacks = (list: readonly ActionAsset[], send: (assetIds: string[]) => Promise<unknown>) => {
    setExpanding(true)
    withStacks(list)
      .then(send, toastError)
      .finally(() => setExpanding(false))
  }

  return {
    count,
    allFavourites,
    allArchived,
    toggleFavourite: () => {
      const favourite = !allFavourites
      if (count > 0) void command.send(ids, (assetIds) => ({ type: 'setFavourite', assetIds, favourite }))
    },
    toggleArchived: () => {
      const archived = !allArchived
      forStacks(assets, async (assetIds) => {
        const { failed } = await command.send(assetIds, (batch) => ({ type: 'setArchived', assetIds: batch, archived }))
        if (failed.length === 0) onDone('archived')
      })
    },
    /** Asks for the album to add to, or with `create` for the name of a new one. */
    askAlbum: (create = false) => setAlbum({ open: true, create }),
    addToAlbum: async (target: Album) => {
      const { failed } = await albums.add(target, ids)
      if (failed.length === 0) onDone('added')
    },
    askTrash: () => {
      if (count > 0) setTrash({ open: true, assets })
    },
    /** Moving between the libraries, when the user has a shared one. */
    move:
      access?.sharedLibraryId === undefined
        ? undefined
        : {
            pending: move.isPending,
            blockOf: (target: LibraryKind) => {
              const block = moveBlock(assets, target, access)
              return block && BLOCKS[block]()
            },
            run: (target: LibraryKind) => move.mutate(target),
          },
    dialogs: (
      <>
        <AddToAlbumDialog
          open={album.open}
          create={album.create}
          onOpenChange={(open) => setAlbum((current) => ({ ...current, open }))}
          assetIds={ids}
          onAdded={() => onDone('added')}
        />
        <ConfirmDialog
          open={trash.open}
          onOpenChange={(open) => setTrash((current) => ({ ...current, open }))}
          pending={command.pending || expanding}
          onConfirm={() =>
            forStacks(trash.assets, async (assetIds) => {
              const { done, failed } = await command.send(assetIds, (batch) => ({ type: 'trash', assetIds: batch }))
              if (done.length > 0) setTrash((current) => ({ ...current, open: false }))
              if (failed.length === 0) onDone('trashed')
            })
          }
          confirmation={trashConfirmation(trash.assets)}
        />
      </>
    ),
  }
}
