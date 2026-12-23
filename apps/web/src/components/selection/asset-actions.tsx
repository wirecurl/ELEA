import {
  ArchiveIcon,
  ArchiveRestoreIcon,
  FolderInputIcon,
  HeartIcon,
  HeartOffIcon,
  SlidersHorizontalIcon,
  SquarePlusIcon,
  Trash2Icon,
  UserIcon,
  UsersIcon,
} from 'lucide-react'
import { type Ref, useImperativeHandle } from 'react'

import { Button } from '@/components/ui/button'
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import type { AssetKind, TimelineStack } from '@/lib/api/schema.gen'
import type { Dated } from '@/lib/capture-time'
import { LIBRARY_KINDS, type Placed } from '@/lib/permissions'
import type { TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import { ActionButton } from './action-button'
import { useAssetActions } from './use-asset-actions'

/** What the actions need to know of an asset. */
export interface ActionAsset extends Placed, Dated {
  kind: AssetKind
  favourite: boolean
  archived: boolean
  /** The stack a grid shows it for. */
  stack?: TimelineStack | null
}

/** A change after which the assets may no longer belong where they are shown. */
export type AssetChange = 'archived' | 'moved' | 'trashed' | 'added' | 'redated'

/** Actions a keyboard shortcut starts, outside the buttons. */
export interface AssetActionsHandle {
  toggleFavourite: () => void
  askTrash: () => void
  askCaptureTime: () => void
  askLocation: () => void
  /** Opens the editor, for a single photo; with `history` that of the photo in it. */
  edit: (history?: boolean) => void
  /** Turns the photos clockwise by quarters. */
  turn: (quarterTurns: 1 | 3) => void
}

/** The actions of `useAssetActions` as the buttons of a toolbar. */
export function AssetActions({
  assets,
  stacks,
  onDone,
  buttonClassName,
  ref,
}: {
  assets: readonly ActionAsset[]
  stacks?: TimelineOf
  onDone: (change: AssetChange) => void
  buttonClassName?: string
  ref?: Ref<AssetActionsHandle>
}) {
  const actions = useAssetActions({ assets, stacks, onDone })
  useImperativeHandle(ref, () => ({
    toggleFavourite: actions.toggleFavourite,
    askTrash: actions.askTrash,
    askCaptureTime: actions.askCaptureTime,
    askLocation: actions.askLocation,
    edit: (history) => actions.edit?.(history),
    turn: actions.turn,
  }))
  const { move } = actions

  return (
    <>
      {actions.edit && (
        <ActionButton
          label={m.action_edit()}
          shortcut="E"
          icon={SlidersHorizontalIcon}
          className={buttonClassName}
          onClick={() => actions.edit?.()}
        />
      )}
      <ActionButton
        label={actions.allFavourites ? m.action_unfavourite() : m.action_favourite()}
        shortcut="F"
        icon={actions.allFavourites ? HeartOffIcon : HeartIcon}
        className={buttonClassName}
        onClick={actions.toggleFavourite}
      />
      <ActionButton
        label={m.action_add_to_album()}
        icon={SquarePlusIcon}
        className={buttonClassName}
        onClick={() => actions.askAlbum()}
      />
      <ActionButton
        label={actions.allArchived ? m.action_unarchive() : m.action_archive()}
        icon={actions.allArchived ? ArchiveRestoreIcon : ArchiveIcon}
        className={buttonClassName}
        onClick={actions.toggleArchived}
      />
      {move && (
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
                      disabled={move.pending}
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
            {LIBRARY_KINDS.map((target) => {
              const block = move.blockOf(target)
              const Icon = target === 'shared' ? UsersIcon : UserIcon
              return (
                <DropdownMenuItem key={target} disabled={block !== undefined} onClick={() => move.run(target)}>
                  <Icon />
                  <span className="flex min-w-0 flex-col">
                    <span>{target === 'shared' ? m.move_to_shared() : m.move_to_personal()}</span>
                    {block && <span className="text-xs font-normal text-pretty">{block}</span>}
                  </span>
                </DropdownMenuItem>
              )
            })}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      <ActionButton
        label={m.action_trash()}
        shortcut="Delete"
        icon={Trash2Icon}
        className={buttonClassName}
        onClick={actions.askTrash}
      />
      {actions.dialogs}
    </>
  )
}
