import { useMutation, useQueryClient } from '@tanstack/react-query'
import { cn } from 'cn'
import {
  ArchiveIcon,
  ArchiveRestoreIcon,
  FolderInputIcon,
  HeartIcon,
  HeartOffIcon,
  type LucideIcon,
  SquarePlusIcon,
  Trash2Icon,
  UserIcon,
  UsersIcon,
} from 'lucide-react'
import { type Ref, useImperativeHandle, useState } from 'react'
import { toast } from 'sonner'

import { AddToAlbumDialog } from '@/components/albums/add-to-album-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { useAccess } from '@/hooks/use-access'
import { moveAssets } from '@/lib/api/endpoints'
import type { LibraryKind } from '@/lib/api/schema.gen'
import { useCommand } from '@/lib/commands/use-command'
import { formatCount } from '@/lib/format'
import { type MoveBlock, moveBlock, type Placed } from '@/lib/permissions'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** What the actions need to know of an asset. */
export interface ActionAsset extends Placed {
  id: string
  favourite: boolean
  archived: boolean
}

/** Actions a keyboard shortcut starts, outside the buttons. */
export interface AssetActionsHandle {
  toggleFavourite: () => void
  askTrash: () => void
}

const BLOCKS: Record<MoveBlock, () => string> = {
  no_shared_library: m.move_no_shared_library,
  already_there: m.move_already_there,
  not_contributor: m.move_not_contributor,
}

/**
 * Favourite, add to an album, archive, move between the libraries and trash, for one asset or a selection.
 * `onDone` follows a change that takes the assets out of where they are shown.
 */
export function AssetActions({
  assets,
  onDone,
  buttonClassName,
  ref,
}: {
  assets: readonly ActionAsset[]
  onDone: () => void
  buttonClassName?: string
  ref?: Ref<AssetActionsHandle>
}) {
  const queryClient = useQueryClient()
  const access = useAccess()
  const command = useCommand()
  const [albumOpen, setAlbumOpen] = useState(false)
  const [trashOpen, setTrashOpen] = useState(false)
  const ids = assets.map((asset) => asset.id)
  const count = assets.length
  const allFavourites = count > 0 && assets.every((asset) => asset.favourite)
  const allArchived = count > 0 && assets.every((asset) => asset.archived)
  const inShared =
    access?.sharedLibraryId !== undefined && assets.some((asset) => asset.libraryId === access.sharedLibraryId)

  const toggleFavourite = () => {
    if (count > 0) command.mutate({ type: 'setFavourite', assetIds: ids, favourite: !allFavourites })
  }
  useImperativeHandle(ref, () => ({ toggleFavourite, askTrash: () => count > 0 && setTrashOpen(true) }))

  const move = useMutation({
    mutationFn: (target: LibraryKind) => moveAssets({ assetIds: ids, target }),
    onSuccess: (_, target) => {
      toast.success(
        target === 'shared'
          ? m.move_done_shared({ count, shown: formatCount(count) })
          : m.move_done_personal({ count, shown: formatCount(count) }),
      )
      onDone()
    },
    onError: toastError,
    onSettled: () =>
      Promise.all(
        [['timeline'], ['albums'], ...ids.map((id) => ['assets', id])].map((queryKey) =>
          queryClient.invalidateQueries({ queryKey }),
        ),
      ),
  })

  return (
    <>
      <Action
        label={allFavourites ? m.action_unfavourite() : m.action_favourite()}
        shortcut="F"
        icon={allFavourites ? HeartOffIcon : HeartIcon}
        className={buttonClassName}
        onClick={toggleFavourite}
      />
      <Action
        label={m.action_add_to_album()}
        icon={SquarePlusIcon}
        className={buttonClassName}
        onClick={() => setAlbumOpen(true)}
      />
      <Action
        label={allArchived ? m.action_unarchive() : m.action_archive()}
        icon={allArchived ? ArchiveRestoreIcon : ArchiveIcon}
        className={buttonClassName}
        onClick={() =>
          command.mutate({ type: 'setArchived', assetIds: ids, archived: !allArchived }, { onSuccess: onDone })
        }
      />
      {access?.sharedLibraryId !== undefined && (
        <DropdownMenu>
          <Tooltip>
            <TooltipTrigger
              render={
                <DropdownMenuTrigger
                  render={
                    <Button
                      variant="ghost"
                      size="icon-lg"
                      aria-label={m.action_move()}
                      disabled={move.isPending}
                      className={buttonClassName}
                    />
                  }
                />
              }
            >
              <FolderInputIcon />
            </TooltipTrigger>
            <TooltipContent>{m.action_move()}</TooltipContent>
          </Tooltip>
          <DropdownMenuContent align="end" className="w-72">
            {(['shared', 'personal'] as const).map((target) => {
              const block = moveBlock(assets, target, access)
              const Icon = target === 'shared' ? UsersIcon : UserIcon
              return (
                <DropdownMenuItem key={target} disabled={block !== undefined} onClick={() => move.mutate(target)}>
                  <Icon />
                  <span className="flex min-w-0 flex-col">
                    <span>{target === 'shared' ? m.move_to_shared() : m.move_to_personal()}</span>
                    {block && <span className="text-xs font-normal text-pretty">{BLOCKS[block]()}</span>}
                  </span>
                </DropdownMenuItem>
              )
            })}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      <Action
        label={m.action_trash()}
        shortcut="Delete"
        icon={Trash2Icon}
        className={buttonClassName}
        onClick={() => setTrashOpen(true)}
      />
      <AddToAlbumDialog open={albumOpen} onOpenChange={setAlbumOpen} assetIds={ids} onAdded={onDone} />
      <ConfirmDialog
        open={trashOpen}
        onOpenChange={setTrashOpen}
        pending={command.isPending}
        onConfirm={() =>
          command.mutate(
            { type: 'trash', assetIds: ids },
            {
              onSuccess: () => {
                setTrashOpen(false)
                onDone()
              },
            },
          )
        }
        confirmation={{
          title: m.trash_confirm_title({ count, shown: formatCount(count) }),
          description: inShared ? m.trash_confirm_shared() : m.trash_confirm_personal(),
          confirm: m.action_trash(),
          destructive: true,
        }}
      />
    </>
  )
}

function Action({
  label,
  shortcut,
  icon: Icon,
  className,
  onClick,
}: {
  label: string
  shortcut?: string
  icon: LucideIcon
  className?: string
  onClick: () => void
}) {
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <Button
            variant="ghost"
            size="icon-lg"
            aria-label={label}
            aria-keyshortcuts={shortcut}
            className={cn(className)}
            onClick={onClick}
          />
        }
      >
        <Icon />
      </TooltipTrigger>
      <TooltipContent>
        {shortcut ? `${label} (${shortcut === 'Delete' ? m.key_delete() : shortcut})` : label}
      </TooltipContent>
    </Tooltip>
  )
}
