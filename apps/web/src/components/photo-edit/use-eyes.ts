import { useEffect, useEffectEvent, useState } from 'react'

import type { RedEye } from '@/lib/api/schema.gen'
import type { Source } from '@/lib/color/painter'
import { spaceOf } from '@/lib/color/source-space'
import type { Draft, Size } from '@/lib/photo-edit'
import type { PhotoFile } from '@/lib/readable'
import { findInFile, findInPreview, type Place } from '@/lib/retouch/eye-search'
import { apart, areOfOne, MAX_EYES, NO_EYES } from '@/lib/retouch/eyes'
import { toastError } from '@/lib/toast-error'

import { useFullPhoto } from './use-full-photo'

/** A place where a pupil is being looked for, one after the other. */
export interface WaitingEye extends Place {
  /** The eye that is moved there; without one it becomes another. */
  replaces?: RedEye
  /** What the preview has there, once that was not sure enough and the file is to tell. */
  rough?: { eye?: RedEye }
}

/** What there is to say about what was done last. */
export type EyeNotice = 'none' | 'full'

const NOBODY = -1

/** The red eyes of a photo as they are tapped, moved and removed. Each becomes part of the draft once it is found. */
export function useEyes({
  ground,
  file,
  size,
  draft,
  onEyes,
  onSettle,
}: {
  /** The preview of the photo as its file has it. */
  ground: Source | undefined
  file: PhotoFile | undefined
  size: Size | undefined
  draft: Draft | undefined
  onEyes: (eyes: readonly RedEye[]) => void
  onSettle: () => void
}) {
  const [picked, setPicked] = useState(NOBODY)
  const [shows, setShows] = useState(true)
  const [notice, setNotice] = useState<EyeNotice>()
  const [waiting, setWaiting] = useState<readonly WaitingEye[]>([])

  const eyes = draft?.eyes ?? NO_EYES
  const chosen = picked in eyes ? picked : NOBODY
  const [first] = waiting
  const needsFile = first?.rough !== undefined
  const full = useFullPhoto(file, needsFile, size)
  const isLost = full.state === 'failed' || full.state === 'unsupported'
  const long = size && Math.max(size.width, size.height)

  const end = useEffectEvent((done: WaitingEye, eye: RedEye | undefined) => {
    setWaiting((held) => held.filter((each) => each !== done))
    const { replaces } = done
    const index = replaces ? eyes.indexOf(replaces) : eyes.length
    if (index < 0) return
    setNotice(eye ? undefined : 'none')
    if (!eye) return
    const known = eyes.findIndex((other) => other !== replaces && areOfOne(other, eye))
    setPicked(known < 0 ? index : known)
    if (known >= 0) return
    onEyes(eyes.toSpliced(index, 1, eye))
    onSettle()
  })
  useEffect(() => {
    if (!first || !ground || !long) return
    let isWanted = true
    const space = spaceOf(ground)
    const look = async () => {
      if (!first.rough) {
        const { eye, sure } = await findInPreview(ground, first, long, space)
        if (!isWanted) return
        if (sure) end(first, eye)
        else setWaiting((held) => held.map((each) => (each === first ? { ...first, rough: { eye } } : each)))
      } else if (full.image || isLost) {
        const eye = full.image ? await findInFile(full.image, first, ground, space) : first.rough.eye
        if (isWanted) end(first, eye)
      }
    }
    look().catch((error: unknown) => {
      if (!isWanted) return
      setWaiting((held) => held.filter((each) => each !== first))
      toastError(error)
    })
    return () => {
      isWanted = false
    }
  }, [first, ground, long, full.image, isLost])

  return {
    eyes,
    chosen,
    waiting,
    /** Whether the file has to be loaded first, which may take a while. */
    isLoading: needsFile && full.state === 'loading',
    shows,
    notice,
    setShows,
    choose: (index: number) => {
      setNotice(undefined)
      setPicked(index)
    },
    /** Looks for the pupil that somebody points at. */
    add: (place: Place) => {
      const news = waiting.filter(({ replaces }) => !replaces)
      // The second click of a double one.
      if (news.some(({ at }) => apart(at, place.at) < place.reach)) return
      const isFull = eyes.length + news.length >= MAX_EYES
      setNotice(isFull ? 'full' : undefined)
      if (isFull) return
      setPicked(NOBODY)
      setWaiting((held) => [...held, place])
    },
    /** Has an eye be another pupil, if there is one. */
    move: (index: number, place: Place) => {
      const replaces = eyes[index]
      setNotice(undefined)
      setWaiting((held) => [...held.filter((each) => each.replaces !== replaces), { ...place, replaces }])
    },
    remove: (index: number) => {
      setNotice(undefined)
      setPicked(NOBODY)
      setWaiting((held) => held.filter(({ replaces }) => replaces !== eyes[index]))
      onEyes(eyes.toSpliced(index, 1))
    },
    /** What was said last is over, as more is done. */
    hush: () => setNotice(undefined),
    /** Takes back what was tapped last while it is looked for. Whether there was something. */
    drop: (): boolean => {
      setNotice(undefined)
      setWaiting((held) => held.slice(0, -1))
      return waiting.length > 0
    },
  }
}

export type Eyes = ReturnType<typeof useEyes>
