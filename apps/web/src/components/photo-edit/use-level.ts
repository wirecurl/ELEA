import { useEffect, useEffectEvent, useState } from 'react'

import { smallPicture } from '@/lib/color/painter'
import { findLevel } from '@/lib/level/level'
import type { Lies } from '@/lib/level/module'
import type { Draft, Level } from '@/lib/photo-edit'
import { toastError } from '@/lib/toast-error'

/** Enough of a photo for the lines in it. */
const LEVEL_PIXELS = 800_000

/** Has the photo in `image` looked at for how it has to be straightened and tilted, which `onFound` is told. */
export function useLevel(
  image: HTMLImageElement | undefined,
  draft: Draft | undefined,
  onFound: (level: Level | undefined) => void,
): () => void {
  const [asked, setAsked] = useState<Lies>()
  const tell = useEffectEvent(({ mirrored, quarterTurns }: Lies, level: Level | undefined) => {
    if (draft && (draft.mirrored !== mirrored || draft.quarterTurns !== quarterTurns)) setAsked(draft)
    else {
      setAsked(undefined)
      onFound(level)
    }
  })
  useEffect(() => {
    const picture = image && asked && smallPicture(image, LEVEL_PIXELS)
    if (!picture) return
    let isWanted = true
    const { mirrored, quarterTurns } = asked
    findLevel({ picture, mirrored, quarterTurns }).then(
      (level) => {
        if (isWanted) tell(asked, level)
      },
      (error: unknown) => {
        if (!isWanted) return
        setAsked(undefined)
        toastError(error)
      },
    )
    return () => {
      isWanted = false
    }
  }, [image, asked])
  return () => setAsked((held) => held ?? draft)
}
