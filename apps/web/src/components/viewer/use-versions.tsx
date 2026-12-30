import { useQuery } from '@tanstack/react-query'
import { BookmarkIcon } from 'lucide-react'
import { useEffect, useEffectEvent, useRef, useState } from 'react'

import { drawEdit } from '@/components/photo-edit/draw-edit'
import { shownDrawing } from '@/components/photo-edit/show-edits'
import { usePhotoEdits } from '@/components/photo-edit/use-photo-edits'
import { usePhotoVersions } from '@/components/photo-edit/use-photo-versions'
import { usePreviewSource } from '@/components/photo-edit/use-preview-source'
import { KeepVersionDialog, RenameVersionDialog } from '@/components/photo-edit/version-dialog'
import { librariesQuery, serverInfoQuery, uneditedPreviewUrl } from '@/lib/api/endpoints'
import type { Asset } from '@/lib/api/schema.gen'
import type { DrawnEdit } from '@/lib/drawn-edits'
import type { ActionEntry } from '@/lib/entries'
import { photoSize } from '@/lib/photo-edit'
import { isSameVersion, type ShownState, stateName, statesOf, VERSIONS_SINCE } from '@/lib/versions'
import { m } from '@/paraglide/messages'

import { PictureNote } from './picture-note'
import { shownResource } from './resource'
import { VersionStrip } from './version-strip'

export const VERSIONS_KEY = 'Shift+V'

/**
 * The versions of a photo in a strip below it. One that is looked at takes the place of the photo in the viewer alone;
 * nothing changes until it is chosen.
 */
export function useVersions(assetId: string, asset: Asset | undefined) {
  const server = useQuery(serverInfoQuery)
  const libraries = useQuery(librariesQuery)
  // With the photo it is open for, as the viewer goes on to others.
  const [open, setOpen] = useState<{ assetId: string; picked?: { key: string; current: ShownState } }>()
  const [keeps, setKeeps] = useState<ShownState>()
  const [renames, setRenames] = useState<string>()
  const [choosing, setChoosing] = useState(false)
  const edits = usePhotoEdits()
  const versions = usePhotoVersions(assetId)

  const photo = asset?.kind === 'image' && (server.data?.editing ?? 0) >= VERSIONS_SINCE ? asset : undefined
  const isOpen = photo !== undefined && open?.assetId === assetId
  const states = photo ? statesOf(photo) : []
  const current = states.find(({ isCurrent }) => isCurrent)
  // After an edit it is the outcome that is looked at.
  if (isOpen && open.picked && current && !isSameVersion(open.picked.current, current)) setOpen({ assetId })
  // One that is no version any more goes with its tile.
  const picked = states.find(({ key }) => key === open?.picked?.key) ?? current
  const tried = isOpen && picked && (!picked.isCurrent || choosing) ? picked : undefined
  const pictures = usePictures(isOpen ? photo : undefined, tried)
  const picture = tried && pictures.get(tried.key)

  const [image, setImage] = useState<HTMLImageElement>()
  const file = photo && shownResource(photo)
  const size = image && photoSize(file, { width: image.naturalWidth, height: image.naturalHeight })
  const source = usePreviewSource(image, size)

  const close = () => setOpen(undefined)
  const entry: ActionEntry | undefined =
    photo && (photo.edit != null || (photo.versions ?? []).length > 0)
      ? {
          key: 'versions',
          label: m.versions(),
          icon: BookmarkIcon,
          shortcut: VERSIONS_KEY,
          run: () => (isOpen ? close() : setOpen({ assetId })),
        }
      : undefined
  const choose = async () => {
    if (!tried) return
    setChoosing(true)
    const done = tried.isOriginal ? edits.reset(assetId) : edits.goTo(assetId, tried, stateName(tried))
    await done.finally(() => setChoosing(false))
  }

  return {
    entry,
    isOpen,
    /** Drops what is looked at without a change; missing while the strip is not open. */
    close: isOpen ? close : undefined,
    /** The version that is looked at instead of what the photo shows, once it is drawn. */
    picture: picture === 'failed' ? undefined : picture,
    note: tried && (
      <PictureNote loading={picture === undefined}>
        {picture === undefined
          ? m.versions_loading()
          : picture === 'failed'
            ? m.versions_unshowable()
            : stateName(tried)}
      </PictureNote>
    ),
    strip: isOpen && picked && (
      <>
        <img
          key={assetId}
          src={uneditedPreviewUrl(assetId, file?.id)}
          alt=""
          hidden
          onLoad={({ currentTarget }) => setImage(currentTarget)}
        />
        <VersionStrip
          states={states}
          picked={picked}
          source={source}
          shared={libraries.data?.find(({ id }) => id === photo.libraryId)?.kind === 'shared'}
          pending={choosing}
          onPick={({ key }) => setOpen({ assetId, picked: current && { key, current } })}
          onChoose={() => void choose()}
          onKeep={setKeeps}
          onRename={setRenames}
          onDrop={({ name, edit, style }) => void versions.drop({ name, edit, style })}
          onClose={close}
        />
      </>
    ),
    dialogs: (
      <>
        <KeepVersionDialog
          state={keeps}
          versions={photo?.versions ?? []}
          onClose={() => setKeeps(undefined)}
          onKeep={async (name) => {
            if (keeps) await versions.keep(name, keeps)
          }}
        />
        <RenameVersionDialog
          name={renames}
          versions={photo?.versions ?? []}
          onClose={() => setRenames(undefined)}
          onRename={versions.rename}
        />
      </>
    ),
  }
}

type Pictures = ReadonlyMap<string, DrawnEdit | 'failed'>
const NO_PICTURES: Pictures = new Map()

/** The photo as this browser draws it in every state that was `wanted`, held for as long as there is an asset. */
function usePictures(asset: Asset | undefined, wanted: ShownState | undefined): Pictures {
  const [pictures, setPictures] = useState(NO_PICTURES)
  const held = useRef<Map<string, DrawnEdit | 'failed'>>(undefined)
  const id = asset?.id
  const key = wanted?.key

  useEffect(() => {
    if (id === undefined) return
    const own = new Map<string, DrawnEdit | 'failed'>()
    held.current = own
    return () => {
      held.current = undefined
      for (const picture of own.values()) if (picture !== 'failed') URL.revokeObjectURL(picture.url)
      setPictures(NO_PICTURES)
    }
  }, [id])

  const draw = useEffectEvent(async () => {
    const drawing = asset && wanted && (await drawEdit(asset, wanted.edit, false))
    return drawing && shownDrawing(drawing, wanted.edit)
  })
  useEffect(() => {
    const own = held.current
    if (!own || key === undefined || (own.get(key) ?? 'failed') !== 'failed') return
    void draw()
      .catch(() => undefined)
      .then((picture) => {
        // It may have been drawn twice, or for nothing.
        if (held.current !== own || (own.get(key) ?? 'failed') !== 'failed') {
          if (picture) URL.revokeObjectURL(picture.url)
          return
        }
        own.set(key, picture ?? 'failed')
        setPictures(new Map(own))
      })
  }, [id, key])

  return pictures
}
