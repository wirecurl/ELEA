import { useQuery } from '@tanstack/react-query'
import {
  ArchiveIcon,
  ArchiveRestoreIcon,
  CalendarClockIcon,
  ClipboardPasteIcon,
  CopyIcon,
  DownloadIcon,
  FolderInputIcon,
  HeartIcon,
  HeartOffIcon,
  ListIcon,
  MapPinIcon,
  MaximizeIcon,
  PaletteIcon,
  PlusIcon,
  RotateCcwSquareIcon,
  RotateCwSquareIcon,
  SlidersHorizontalIcon,
  SquareLibraryIcon,
  SquarePlusIcon,
  Trash2Icon,
  UserIcon,
  UsersIcon,
} from 'lucide-react'
import type { ReactNode } from 'react'

import type { MenuTarget } from '@/components/grid/tile-context-menu'
import {
  ContextMenuContent,
  ContextMenuGroup,
  ContextMenuItem,
  ContextMenuLabel,
  ContextMenuSeparator,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
} from '@/components/ui/context-menu'
import { canAddTo } from '@/lib/albums'
import { albumsQuery } from '@/lib/api/endpoints'
import { formatCount } from '@/lib/format'
import { LIBRARY_KINDS } from '@/lib/permissions'
import type { TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import type { ActionAsset } from './asset-actions'
import { useAssetActions } from './use-asset-actions'
import { useDownload } from './use-download'

/** The albums the add-to-album submenu lists, the newest first; the dialog reaches the others. */
const LISTED_ALBUMS = 5

/** A menu item's label with the reason it cannot be used below it. */
export const Blocked = ({ label, reason }: { label: string; reason: string | undefined }) => (
  <span className="flex min-w-0 flex-col">
    <span>{label}</span>
    {reason && <span className="text-xs font-normal text-pretty">{reason}</span>}
  </span>
)

/**
 * The context menu of library tiles: open, favourite, add to an album, edit, turn, correct, archive, move, download
 * and trash, with the same confirmations as the selection bar. An action that takes the assets away clears a selection
 * it acted on.
 */
export function AssetMenu({
  target,
  assets,
  stacks,
  onOpen,
  onClear,
  children,
}: {
  target: MenuTarget
  /** The assets of the target. */
  assets: readonly ActionAsset[]
  /** The timeline whose stacks the assets stand for. */
  stacks?: TimelineOf
  /** Opens the asset of the target; without it there is no such item. */
  onOpen?: () => void
  onClear: () => void
  /** Items of the grid's own, such as removing from an album. */
  children?: ReactNode
}) {
  const actions = useAssetActions({
    assets,
    stacks,
    onDone: () => {
      if (target.selection) onClear()
    },
  })
  const download = useDownload(target.ids)
  const albums = useQuery(albumsQuery).data?.filter(canAddTo)
  const listed = albums?.slice(0, LISTED_ALBUMS) ?? []
  const { count, move } = actions

  return (
    <>
      <ContextMenuContent className="w-64">
        {target.selection && count > 1 && (
          <ContextMenuGroup>
            <ContextMenuLabel>{m.selection_count({ shown: formatCount(count) })}</ContextMenuLabel>
          </ContextMenuGroup>
        )}
        {onOpen && (
          <>
            <ContextMenuItem onClick={onOpen}>
              <MaximizeIcon />
              {m.menu_open()}
            </ContextMenuItem>
            <ContextMenuSeparator />
          </>
        )}
        <ContextMenuItem onClick={actions.toggleFavourite}>
          {actions.allFavourites ? <HeartOffIcon /> : <HeartIcon />}
          {actions.allFavourites ? m.action_unfavourite() : m.action_favourite()}
        </ContextMenuItem>
        <ContextMenuSub>
          <ContextMenuSubTrigger>
            <SquarePlusIcon />
            {m.action_add_to_album()}
          </ContextMenuSubTrigger>
          <ContextMenuSubContent className="w-56">
            {listed.map((album) => (
              <ContextMenuItem key={album.id} onClick={() => void actions.addToAlbum(album)}>
                <SquareLibraryIcon />
                <span className="truncate">{album.name}</span>
              </ContextMenuItem>
            ))}
            {listed.length > 0 && <ContextMenuSeparator />}
            {(albums === undefined || albums.length > LISTED_ALBUMS) && (
              <ContextMenuItem onClick={() => actions.askAlbum()}>
                <ListIcon />
                {m.menu_album_other()}
              </ContextMenuItem>
            )}
            <ContextMenuItem onClick={() => actions.askAlbum(true)}>
              <PlusIcon />
              {m.menu_album_new()}
            </ContextMenuItem>
          </ContextMenuSubContent>
        </ContextMenuSub>
        {children}
        {actions.edit && (
          <ContextMenuItem onClick={() => actions.edit?.()}>
            <SlidersHorizontalIcon />
            {m.action_edit()}
          </ContextMenuItem>
        )}
        {actions.turnable && (
          <>
            <ContextMenuItem onClick={() => actions.turn(3)}>
              <RotateCcwSquareIcon />
              {m.action_turn_left()}
            </ContextMenuItem>
            <ContextMenuItem onClick={() => actions.turn(1)}>
              <RotateCwSquareIcon />
              {m.action_turn_right()}
            </ContextMenuItem>
            <ContextMenuItem onClick={actions.askStyle}>
              <PaletteIcon />
              {m.action_style()}
            </ContextMenuItem>
          </>
        )}
        {actions.copyColour && (
          <ContextMenuItem onClick={() => void actions.copyColour?.()}>
            <CopyIcon />
            {m.action_colour_copy()}
          </ContextMenuItem>
        )}
        {actions.pasteColour && (
          <ContextMenuItem onClick={actions.pasteColour}>
            <ClipboardPasteIcon />
            {m.action_colour_paste()}
          </ContextMenuItem>
        )}
        <ContextMenuItem onClick={actions.askCaptureTime}>
          <CalendarClockIcon />
          {m.action_correct_time()}
        </ContextMenuItem>
        <ContextMenuItem onClick={actions.askLocation}>
          <MapPinIcon />
          {m.action_correct_location()}
        </ContextMenuItem>
        <ContextMenuItem onClick={actions.toggleArchived}>
          {actions.allArchived ? <ArchiveRestoreIcon /> : <ArchiveIcon />}
          {actions.allArchived ? m.action_unarchive() : m.action_archive()}
        </ContextMenuItem>
        {move && (
          <ContextMenuSub>
            <ContextMenuSubTrigger disabled={move.pending}>
              <FolderInputIcon />
              {m.action_move()}
            </ContextMenuSubTrigger>
            <ContextMenuSubContent className="w-72">
              {LIBRARY_KINDS.map((library) => {
                const block = move.blockOf(library)
                const Icon = library === 'shared' ? UsersIcon : UserIcon
                return (
                  <ContextMenuItem key={library} disabled={block !== undefined} onClick={() => move.run(library)}>
                    <Icon />
                    <Blocked label={library === 'shared' ? m.move_to_shared() : m.move_to_personal()} reason={block} />
                  </ContextMenuItem>
                )
              })}
            </ContextMenuSubContent>
          </ContextMenuSub>
        )}
        <ContextMenuItem disabled={download.blocked !== undefined} onClick={download.start}>
          <DownloadIcon />
          <Blocked label={m.action_download()} reason={download.blocked} />
        </ContextMenuItem>
        <ContextMenuSeparator />
        <ContextMenuItem variant="destructive" onClick={actions.askTrash}>
          <Trash2Icon />
          {m.menu_trash()}
        </ContextMenuItem>
      </ContextMenuContent>
      {actions.dialogs}
    </>
  )
}
