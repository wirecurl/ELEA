import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { toast } from 'sonner'

import { AddToAlbumDialog } from '@/components/albums/add-to-album-dialog'
import { useAddToAlbum } from '@/components/albums/use-add-to-album'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { CopiesDialog } from '@/components/copies/copies-dialog'
import { CaptureTimeDialog } from '@/components/corrections/capture-time-dialog'
import { ContentDialog } from '@/components/corrections/content-dialog'
import { LocationDialog } from '@/components/corrections/location-dialog'
import { HideDialog } from '@/components/hidden/hide-dialog'
import { LabelsDialog } from '@/components/labels/labels-dialog'
import { PhotoEditor } from '@/components/photo-edit/photo-editor'
import { StyleDialog } from '@/components/photo-edit/style-dialog'
import { useCopyColour } from '@/components/photo-edit/use-copy-colour'
import { usePhotoEdits } from '@/components/photo-edit/use-photo-edits'
import { TrimEditor } from '@/components/video-trim/trim-editor'
import { useVideoTrims } from '@/components/video-trim/use-video-trims'
import { useAccess } from '@/hooks/use-access'
import { assetQuery, moveAssets, serverInfoQuery } from '@/lib/api/endpoints'
import type { Album, LibraryKind } from '@/lib/api/schema.gen'
import type { Dated } from '@/lib/capture-time'
import { sendAndReport, useBatchedCommand } from '@/lib/commands/use-batched-command'
import { useCopiedColour } from '@/lib/copied-colour'
import { COPYING } from '@/lib/copies'
import { formatCount } from '@/lib/format'
import { type MoveBlock, moveBlock } from '@/lib/permissions'
import { shortcutLabel } from '@/lib/shortcuts'
import type { TimelineOf } from '@/lib/timeline/views'
import { toastError } from '@/lib/toast-error'
import { TRIMMING } from '@/lib/trim'
import { m } from '@/paraglide/messages'

import type { ActionAsset, AssetChange } from './action-asset'
import { ASSET_KEYS } from './asset-keys'
import { standsForStack, withStacks } from './stacks'

const BLOCKS: Record<MoveBlock, () => string> = {
  no_shared_library: m.move_no_shared_library,
  already_there: m.move_already_there,
  not_contributor: m.move_not_contributor,
}

const idsOf = (assets: readonly { id: string }[]) => assets.map((asset) => asset.id)

/**
 * Favourite, add to an album, archive, hide, correct, move between the libraries and trash, for one asset or a
 * selection, with the dialogs that ask first; `dialogs` must stay rendered while they are open. `onDone` follows a
 * change that may take the assets out of where they are shown.
 *
 * With `stacks`, an asset that stands for a stack in that timeline is archived, corrected, moved and trashed with every
 * asset of the stack the timeline shows, so the stack goes as one; favourites, albums, stars, keywords and edits take
 * only the asset shown.
 */
export function useAssetActions({
  assets,
  stacks,
  asksEdit = false,
  onTrim,
  onDone,
}: {
  assets: readonly ActionAsset[]
  stacks?: TimelineOf
  /** Asks the server whether a single photo is edited or a video trimmed, where its list does not say. */
  asksEdit?: boolean
  /** Told when the editor of a video opens over it. */
  onTrim?: () => void
  onDone: (change: AssetChange) => void
}) {
  const queryClient = useQueryClient()
  const access = useAccess()
  const command = useBatchedCommand()
  const albums = useAddToAlbum()
  const [album, setAlbum] = useState<{ open: boolean; create: boolean }>({ open: false, create: false })
  // The assets the trash dialog asks about, kept while it is open even if a live update takes them from the view.
  const [trash, setTrash] = useState<{ open: boolean; assets: readonly ActionAsset[] }>({ open: false, assets: [] })
  const [hiding, setHiding] = useState<{ open: boolean; ids: readonly string[] }>({ open: false, ids: [] })
  const [labelling, setLabelling] = useState<{ open: boolean; ids: readonly string[] }>({ open: false, ids: [] })
  const [captureTime, setCaptureTime] = useState<{ open: boolean; assets: readonly Dated[] }>({
    open: false,
    assets: [],
  })
  const [location, setLocation] = useState<{ open: boolean; ids: readonly string[] }>({ open: false, ids: [] })
  const [recognised, setRecognised] = useState<{ open: boolean; id?: string }>({ open: false })
  const edits = usePhotoEdits()
  const trims = useVideoTrims()
  const [editing, setEditing] = useState<{ open: boolean; history: boolean; id?: string }>({
    open: false,
    history: false,
  })
  const [trimming, setTrimming] = useState<{ open: boolean; history: boolean; id?: string }>({
    open: false,
    history: false,
  })
  // The photos a look is chosen for, kept while the dialog is open.
  const [styling, setStyling] = useState<{ open: boolean; ids: readonly string[] }>({ open: false, ids: [] })
  const [copying, setCopying] = useState<{ open: boolean; assets: readonly ActionAsset[] }>({ open: false, assets: [] })
  const copied = useCopiedColour()
  const copyColour = useCopyColour()
  const ids = idsOf(assets)
  const photos = idsOf(assets.filter((asset) => asset.kind === 'image'))
  const count = assets.length
  const [photo] = count === 1 && photos.length === 1 ? assets : []
  const [film] = count === 1 && photos.length === 0 ? assets : []
  // An older server would know neither the command nor copies.
  const server = useQuery({ ...serverInfoQuery, enabled: count > 0 })
  const video = (server.data?.editing ?? 0) >= TRIMMING ? film : undefined
  // The timeline says neither whether a photo is edited nor whether a video is trimmed.
  const unknown =
    photo && photo.edit === undefined ? photo.id : video && video.trim === undefined ? video.id : undefined
  const detail = useQuery({ ...assetQuery(unknown ?? ''), enabled: unknown !== undefined && asksEdit })
  const edited = (photo?.edit ?? detail.data?.edit) != null
  const trimmed = (video?.trim ?? detail.data?.trim) != null
  const isStack = (asset: ActionAsset) => stacks !== undefined && standsForStack(asset)
  const expand = async (list: readonly ActionAsset[]): Promise<Dated[]> =>
    stacks ? withStacks(queryClient, stacks, list) : [...list]
  const trashConfirmation = (list: readonly ActionAsset[]) => {
    const total = list.reduce((sum, asset) => sum + (isStack(asset) ? (asset.stack?.size ?? 1) : 1), 0)
    const inShared =
      access?.sharedLibraryId !== undefined && list.some((asset) => asset.libraryId === access.sharedLibraryId)
    return {
      title: m.trash_confirm_title({ count: total, shown: formatCount(total) }),
      description: [
        list.some(isStack) && m.trash_confirm_stacks(),
        inShared ? m.trash_confirm_shared() : m.trash_confirm_personal(),
      ]
        .filter(Boolean)
        .join(' '),
      confirm: m.action_trash(),
      destructive: true,
      focusConfirm: true,
    }
  }
  const allFavourites = count > 0 && assets.every((asset) => asset.favourite)
  const allArchived = count > 0 && assets.every((asset) => asset.archived)

  const move = useMutation({
    mutationFn: async (target: LibraryKind) => {
      const assetIds = idsOf(await expand(assets))
      return sendAndReport(assetIds, (batch) => moveAssets({ assetIds: batch, target }))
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
  /** Goes on with the selection and its stacks, once their assets are known. */
  const [expanding, setExpanding] = useState(false)
  const forStacks = (list: readonly ActionAsset[], next: (assets: Dated[]) => unknown) => {
    setExpanding(true)
    expand(list)
      .then(next, toastError)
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
      forStacks(assets, async (list) => {
        const { failed } = await command.send(idsOf(list), (batch) => ({
          type: 'setArchived',
          assetIds: batch,
          archived,
        }))
        if (failed.length === 0) onDone('archived')
      })
    },
    /** The server hides stacks as a whole by itself. */
    askHide: () => {
      if (count > 0) setHiding({ open: true, ids })
    },
    /** Asks for the stars and keywords of the assets, of a stack those of the one shown. */
    askLabels: () => {
      if (count > 0) setLabelling({ open: true, ids })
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
    askCaptureTime: () => {
      if (count > 0) forStacks(assets, (list) => setCaptureTime({ open: true, assets: list }))
    },
    askLocation: () => {
      if (count > 0) forStacks(assets, (list) => setLocation({ open: true, ids: idsOf(list) }))
    },
    /** Corrects what a single photo was recognised as. */
    askContent: photo && (() => setRecognised({ open: true, id: photo.id })),
    /** Opens the editor, with `history` that of the photo in it, when it is a single photo. */
    edit: photo && ((history = false) => setEditing({ open: true, history, id: photo.id })),
    /** Takes the edit off, when it is a single photo with one. */
    reset: photo && edited ? () => edits.reset(photo.id) : undefined,
    /** Opens the editor that trims, with `history` that of the video in it, when it is a single video. */
    trim:
      video &&
      ((history = false) => {
        onTrim?.()
        setTrimming({ open: true, history, id: video.id })
      }),
    /** Shows all of the video, when it is a single one that is trimmed. */
    untrim: video && trimmed ? () => trims.reset(video.id) : undefined,
    /** Whether there is a photo to turn. */
    turnable: photos.length > 0,
    /** Turns the photos among the assets, of a stack the one shown. */
    turn: (quarterTurns: 1 | 3) => {
      if (photos.length > 0) void edits.turn(photos, quarterTurns)
    },
    /** Asks for a look or preset for the photos among the assets. */
    askStyle: () => {
      if (photos.length > 0) setStyling({ open: true, ids: photos })
    },
    copyColour: {
      blocked: photo ? undefined : photos.length === 0 && count > 0 ? m.colour_only_photos() : m.colour_copy_several(),
      run: () => {
        if (!photo) return
        queryClient
          .fetchQuery(assetQuery(photo.id))
          .then(({ edit }) => copyColour(photo.id, edit?.settings, edit?.style), toastError)
      },
    },
    /** Gives the photos among the assets the light and colour copied last. */
    pasteColour: {
      blocked:
        photos.length === 0
          ? m.colour_only_photos()
          : copied
            ? undefined
            : m.colour_paste_none({ key: shortcutLabel(ASSET_KEYS.copyColour) }),
      run: () => {
        if (copied && photos.length > 0) void edits.paste(photos, copied)
      },
    },
    /** Asks how copies to pass on are to be, when the server makes them. */
    askCopies: (server.data?.copying ?? 0) >= COPYING ? () => setCopying({ open: true, assets }) : undefined,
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
        <HideDialog
          open={hiding.open}
          onOpenChange={(open) => setHiding((current) => ({ ...current, open }))}
          ids={hiding.ids}
          onHidden={() => onDone('hidden')}
        />
        <LabelsDialog
          open={labelling.open}
          onOpenChange={(open) => setLabelling((current) => ({ ...current, open }))}
          ids={labelling.ids}
        />
        <CaptureTimeDialog
          open={captureTime.open}
          onOpenChange={(open) => setCaptureTime((current) => ({ ...current, open }))}
          assets={captureTime.assets}
          onDone={() => onDone('redated')}
        />
        <LocationDialog
          open={location.open}
          onOpenChange={(open) => setLocation((current) => ({ ...current, open }))}
          ids={location.ids}
        />
        {recognised.id !== undefined && (
          <ContentDialog
            assetId={recognised.id}
            open={recognised.open}
            onOpenChange={(open) => setRecognised((current) => ({ ...current, open }))}
            onRemoved={(content) => onDone(`no-${content}`)}
          />
        )}
        {editing.id !== undefined && (
          <PhotoEditor
            assetId={editing.id}
            open={editing.open}
            history={editing.history}
            onOpenChange={(open) => setEditing((current) => ({ ...current, open }))}
          />
        )}
        {trimming.id !== undefined && (
          <TrimEditor
            assetId={trimming.id}
            open={trimming.open}
            history={trimming.history}
            onOpenChange={(open) => setTrimming((current) => ({ ...current, open }))}
          />
        )}
        <CopiesDialog
          open={copying.open}
          onOpenChange={(open) => setCopying((current) => ({ ...current, open }))}
          assets={copying.assets}
        />
        <StyleDialog
          open={styling.open}
          onOpenChange={(open) => setStyling((current) => ({ ...current, open }))}
          photos={styling.ids}
          pending={edits.pending}
          onApply={edits.style}
        />
        <ConfirmDialog
          open={trash.open}
          onOpenChange={(open) => setTrash((current) => ({ ...current, open }))}
          pending={command.pending || expanding}
          onConfirm={() =>
            forStacks(trash.assets, async (list) => {
              const { failed } = await command.send(idsOf(list), (batch) => ({ type: 'trash', assetIds: batch }), {
                // Before the tiles go, so the dialog can give the focus back to one of them.
                onApplied: ({ done }) => {
                  if (done.length > 0) setTrash((current) => ({ ...current, open: false }))
                },
              })
              if (failed.length === 0) onDone('trashed')
            })
          }
          confirmation={trashConfirmation(trash.assets)}
        />
      </>
    ),
  }
}
