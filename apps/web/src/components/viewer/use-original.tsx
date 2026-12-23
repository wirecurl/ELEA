import { cn } from 'cn'
import { useEffect, useMemo, useState } from 'react'

import { usePeek } from '@/components/photo-edit/use-peek'
import type { Asset, PhotoEdit } from '@/lib/api/schema.gen'
import { useMadePicture } from '@/lib/made-picture'
import { photoSize, sameEdit, type Size, UNEDITED } from '@/lib/photo-edit'
import { cutOf, wholeOf } from '@/lib/picture-cut'
import { m } from '@/paraglide/messages'

import { PictureNote } from './picture-note'
import { originalPicture } from './resource'

/** How long a note stays that no other picture can be shown. */
export const NOTE_MS = 3000

/**
 * The original of a photo in place of its edit, for a glance or until switched back: with a button by `peek.button`
 * or with the key O. It is loaded ahead, and what shows stays until it is there. A photo that is its own original
 * answers with a note. `drawn` is the edit this browser shows of it before the server does.
 */
export function useOriginal(assetId: string, asset: Asset | undefined, drawn: PhotoEdit | undefined) {
  const [asked, setAsked] = useState<{ assetId: string; shows?: string; on: boolean }>()
  const [loads, setLoads] = useState<ReadonlyMap<string, Size | 'failed'>>(new Map())
  const photo = asset?.kind === 'image' ? asset : undefined
  // The edit in the picture that shows; that of a drawing still to come is not in the one before.
  const edit = drawn ?? (photo?.edit?.state === 'ready' ? photo.edit.settings : undefined)
  const edited = drawn ? !sameEdit(drawn, UNEDITED) : photo?.edit?.rendering != null
  const picture = useMemo(() => photo && originalPicture(photo, edited), [photo, edited])
  const made = useMadePicture(picture?.preview)
  const loaded = picture && loads.get(picture.preview)
  const failed = loaded === 'failed' || (made.isError && !made.isFetching)
  const size = loaded === 'failed' ? undefined : loaded
  const shows = JSON.stringify(edit)
  // Another photo, or another edit of it, is there to be seen itself.
  if (asked && (asked.assetId !== assetId || (photo && asked.shows !== shows))) setAsked(undefined)
  const on = photo !== undefined && asked !== undefined && asked.on
  const noting = on && (!picture || failed)

  useEffect(() => {
    if (!noting) return
    const timer = setTimeout(() => setAsked(undefined), NOTE_MS)
    return () => clearTimeout(timer)
  }, [noting])

  const retry = () => {
    if (!failed) return
    setLoads(new Map())
    if (made.isError) void made.refetch()
  }
  const setOn = (next: boolean) => {
    // A note is there to be read, however short the press was.
    if (!photo || noting) return
    if (next) retry()
    setAsked({ assetId, shows, on: next })
  }
  const peek = usePeek(on, setOn)
  const settle = (url: string, load: Size | 'failed') => setLoads((current) => new Map(current).set(url, load))

  const shown = on && picture && size ? { picture, size } : undefined
  return {
    /** Whether the photo shows other than as it was taken. */
    exists: picture !== undefined,
    on: on && !noting,
    shown: shown !== undefined,
    failed,
    /** Tries again to load one that failed. */
    retry,
    peek,
    /** Switches to it and back, as its entry in the menus does. */
    toggle: () => setOn(!on),
    /** Says whether it took the key: a video has no other picture. */
    onKey: (event: Parameters<typeof peek.onKey>[0]) => photo !== undefined && peek.onKey(event),
    /** How it lies in the photo beside the edited picture, once it has loaded. */
    comparison:
      picture && size
        ? {
            shown: shown !== undefined,
            aspect: size.width / size.height,
            full: picture.full,
            picture: { preview: picture.preview, pixels: size, full: picture.full?.url },
            cut: wholeOf(size),
            editedCut: edit ? cutOf(edit, size) : wholeOf(size),
          }
        : undefined,
    image: picture && made.isSuccess && loaded !== 'failed' && (
      <img
        key={picture.preview}
        src={picture.preview}
        alt=""
        draggable={false}
        data-viewer-original
        // Painted in the frame it is switched to, not a moment later.
        decoding="sync"
        fetchPriority="low"
        onLoad={({ currentTarget }) => {
          const natural = { width: currentTarget.naturalWidth, height: currentTarget.naturalHeight }
          const done = () => settle(picture.preview, photoSize(picture.file, natural))
          void currentTarget.decode().then(done, done)
        }}
        onError={() => settle(picture.preview, 'failed')}
        className={cn('absolute inset-0 size-full object-contain', !shown && 'invisible')}
      />
    ),
    note: (
      <PictureNote loading={on && !noting && !shown}>
        {on &&
          (shown
            ? m.viewer_original()
            : !picture
              ? m.viewer_original_same()
              : failed
                ? m.viewer_original_unshowable()
                : m.viewer_original_loading())}
      </PictureNote>
    ),
  }
}
