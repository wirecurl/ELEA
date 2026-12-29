import { useQuery } from '@tanstack/react-query'
import {
  ArchiveIcon,
  ArchiveRestoreIcon,
  CalendarClockIcon,
  ClipboardPasteIcon,
  CopyIcon,
  DownloadIcon,
  EyeOffIcon,
  FolderInputIcon,
  HeartIcon,
  HeartOffIcon,
  ImageDownIcon,
  ListIcon,
  MapPinIcon,
  MaximizeIcon,
  PaletteIcon,
  PencilRulerIcon,
  PlayIcon,
  PlusIcon,
  RotateCcwSquareIcon,
  RotateCwSquareIcon,
  ScissorsIcon,
  ScanSearchIcon,
  SlidersHorizontalIcon,
  SquareLibraryIcon,
  SquarePlusIcon,
  TagsIcon,
  Trash2Icon,
  Undo2Icon,
  UserIcon,
  UsersIcon,
} from 'lucide-react'

import { canAddTo } from '@/lib/albums'
import { albumsQuery, MAX_COPIES } from '@/lib/api/endpoints'
import type { ActionEntry, EntryGroups, MenuEntry, SubmenuEntry } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { LIBRARY_KINDS } from '@/lib/permissions'
import { SLIDESHOW_KEY } from '@/lib/slideshow'
import type { TimelineOf } from '@/lib/timeline/views'
import { m } from '@/paraglide/messages'

import type { ActionAsset, AssetChange } from './action-asset'
import { ASSET_KEYS } from './asset-keys'
import { useAssetActions } from './use-asset-actions'
import { useDownload } from './use-download'

/** The albums the add-to-album submenu lists, the newest first; the dialog reaches the others. */
const LISTED_ALBUMS = 5

export const slideshowEntry = (run: () => void): ActionEntry => ({
  key: 'slideshow',
  label: m.slideshow(),
  icon: PlayIcon,
  shortcut: SLIDESHOW_KEY,
  run,
})

const only = <T,>(condition: boolean, ...entries: T[]) => (condition ? entries : [])

/**
 * Everything that can be done with photos and videos, once for the menu of a tile, the viewer's menus and the bars:
 * `groups` are the entries of a menu in their order, `entries` those that are worth a button. `keys` is what the
 * shortcuts act on: what makes no sense for the assets, such as turning a video, is missing in the menu, but its key
 * says so. `dialogs` must stay rendered.
 */
export function useAssetEntries({
  assets,
  stacks,
  asksEdit,
  onTrim,
  onDone,
  open,
  slideshow,
  here = [],
  people = [],
  look = [],
  labelsBeside = false,
  download: files,
}: {
  assets: readonly ActionAsset[]
  /** The timeline whose stacks the assets stand for. */
  stacks?: TimelineOf
  /** Whether a menu shows them, for which the server is asked about the edit of a photo where its list does not say. */
  asksEdit?: boolean
  /** Told when the editor of a video opens over it. */
  onTrim?: () => void
  onDone: (change: AssetChange) => void
  /** Opens the asset, where it is not open already. */
  open?: () => void
  /** Starts a slideshow with them. */
  slideshow?: () => void
  /** What only the place they are in offers, such as removing from an album. */
  here?: readonly ActionEntry[]
  /** Corrects who is on the photo. */
  people?: readonly ActionEntry[]
  /** Other ways to look at the photo that is open. */
  look?: readonly MenuEntry[]
  /** Whether the stars and keywords stand beside the photo with a button to change them, so the menu leaves them out. */
  labelsBeside?: boolean
  /** The files of a single asset, instead of a ZIP archive. */
  download?: MenuEntry
}) {
  const actions = useAssetActions({ assets, stacks, asksEdit, onTrim, onDone })
  const archive = useDownload(assets.map((asset) => asset.id))
  const albums = useQuery(albumsQuery).data?.filter(canAddTo)
  const { move, edit, reset, trim, untrim } = actions

  const favourite: ActionEntry = {
    key: 'favourite',
    label: actions.allFavourites ? m.action_unfavourite() : m.action_favourite(),
    icon: actions.allFavourites ? HeartOffIcon : HeartIcon,
    shortcut: ASSET_KEYS.favourite,
    run: actions.toggleFavourite,
  }
  const album: SubmenuEntry = {
    key: 'album',
    label: m.action_add_to_album(),
    icon: SquarePlusIcon,
    groups: [
      (albums ?? []).slice(0, LISTED_ALBUMS).map((target) => ({
        key: target.id,
        label: target.name,
        icon: SquareLibraryIcon,
        run: () => void actions.addToAlbum(target),
      })),
      [
        ...only(albums === undefined || albums.length > LISTED_ALBUMS, {
          key: 'other',
          label: m.menu_album_other(),
          icon: ListIcon,
          run: () => actions.askAlbum(),
        }),
        { key: 'new', label: m.menu_album_new(), icon: PlusIcon, run: () => actions.askAlbum(true) },
      ],
    ],
  }
  const labels: ActionEntry = { key: 'labels', label: m.action_labels(), icon: TagsIcon, run: actions.askLabels }
  const trimmer: ActionEntry | undefined = trim && {
    key: 'trimmer',
    label: m.menu_trim(),
    icon: ScissorsIcon,
    shortcut: ASSET_KEYS.edit,
    run: () => trim(),
  }
  const trimming: ActionEntry[] = [
    ...(trimmer ? [trimmer] : []),
    ...(untrim ? [{ key: 'untrim', label: m.info_edit_reset(), icon: Undo2Icon, run: () => void untrim() }] : []),
  ]
  const editor: ActionEntry | undefined = edit && {
    key: 'editor',
    label: m.menu_editor(),
    icon: SlidersHorizontalIcon,
    shortcut: ASSET_KEYS.edit,
    run: () => edit(),
  }
  const colour: ActionEntry[] = [
    {
      key: 'copy-colour',
      label: m.action_colour_copy(),
      icon: CopyIcon,
      shortcut: ASSET_KEYS.copyColour,
      ...actions.copyColour,
    },
    {
      key: 'paste-colour',
      label: m.action_colour_paste(),
      icon: ClipboardPasteIcon,
      shortcut: ASSET_KEYS.pasteColour,
      ...actions.pasteColour,
    },
  ]
  const unturnable = actions.turnable ? undefined : m.turn_only_photos()
  const editing: SubmenuEntry = {
    key: 'edit',
    label: m.action_edit(),
    icon: SlidersHorizontalIcon,
    groups: [
      editor ? [editor] : [],
      [
        {
          key: 'turn-left',
          label: m.action_turn_left(),
          icon: RotateCcwSquareIcon,
          shortcut: ASSET_KEYS.turnLeft,
          blocked: unturnable,
          run: () => actions.turn(3),
        },
        {
          key: 'turn-right',
          label: m.action_turn_right(),
          icon: RotateCwSquareIcon,
          shortcut: ASSET_KEYS.turnRight,
          blocked: unturnable,
          run: () => actions.turn(1),
        },
      ],
      [{ key: 'style', label: m.action_style(), icon: PaletteIcon, run: actions.askStyle }, ...colour],
      reset ? [{ key: 'reset', label: m.info_edit_reset(), icon: Undo2Icon, run: () => void reset() }] : [],
    ],
  }
  const correct: SubmenuEntry = {
    key: 'correct',
    label: m.menu_correct(),
    icon: PencilRulerIcon,
    groups: [
      [
        {
          key: 'capture-time',
          label: m.menu_correct_time(),
          icon: CalendarClockIcon,
          shortcut: ASSET_KEYS.captureTime,
          run: actions.askCaptureTime,
        },
        {
          key: 'location',
          label: m.menu_correct_location(),
          icon: MapPinIcon,
          shortcut: ASSET_KEYS.location,
          run: actions.askLocation,
        },
        ...(actions.askContent
          ? [{ key: 'content', label: m.menu_correct_content(), icon: ScanSearchIcon, run: actions.askContent }]
          : []),
        ...people,
      ],
    ],
  }
  const archived: ActionEntry = {
    key: 'archive',
    label: actions.allArchived ? m.action_unarchive() : m.action_archive(),
    icon: actions.allArchived ? ArchiveRestoreIcon : ArchiveIcon,
    run: actions.toggleArchived,
  }
  const hide: ActionEntry = { key: 'hide', label: m.action_hide(), icon: EyeOffIcon, run: actions.askHide }
  const zip: ActionEntry = {
    key: 'download',
    label: m.action_download(),
    icon: DownloadIcon,
    blocked: archive.blocked,
    run: archive.start,
  }
  const copies: ActionEntry[] = actions.askCopies
    ? [
        {
          key: 'copies',
          label: m.menu_copies({ count: assets.length }),
          icon: ImageDownIcon,
          blocked: assets.length > MAX_COPIES ? m.copies_too_many({ shown: formatCount(MAX_COPIES) }) : undefined,
          run: actions.askCopies,
        },
      ]
    : []
  const trash: ActionEntry = {
    key: 'trash',
    label: m.menu_trash(),
    icon: Trash2Icon,
    shortcut: ASSET_KEYS.trash,
    destructive: true,
    run: actions.askTrash,
  }

  const groups: EntryGroups = [
    [
      ...(open ? [{ key: 'open', label: m.menu_open(), icon: MaximizeIcon, run: open }] : []),
      ...(slideshow ? [slideshowEntry(slideshow)] : []),
    ],
    [favourite, album, ...only(!labelsBeside, labels), ...here],
    [...only(actions.turnable, editing), ...trimming, correct],
    look,
    [
      archived,
      hide,
      ...(move
        ? [
            {
              key: 'move',
              label: m.action_move(),
              icon: FolderInputIcon,
              busy: move.pending,
              groups: [
                LIBRARY_KINDS.map((target) => ({
                  key: target,
                  label: target === 'shared' ? m.move_to_shared() : m.move_to_personal(),
                  icon: target === 'shared' ? UsersIcon : UserIcon,
                  blocked: move.blockOf(target),
                  run: () => move.run(target),
                })),
              ],
            },
          ]
        : []),
      files ?? zip,
      ...copies,
    ],
    [trash],
  ]

  return {
    actions,
    entries: {
      favourite,
      album,
      editor: editor ? { ...editor, label: m.action_edit() } : trimmer && { ...trimmer, label: m.action_trim() },
      trash: { ...trash, label: m.action_trash() },
    },
    groups,
    keys: actions.turnable ? groups : [...groups, [editing]],
    dialogs: actions.dialogs,
  }
}
