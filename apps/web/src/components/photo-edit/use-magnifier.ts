import { useEffect, useRef, useState } from 'react'

import type { Point } from '@/lib/projection'

/** How long it stays after the last change, so that it can be put elsewhere. */
const LINGER_MS = 3000

/** What shows a part of the photo in its own pixels while its noise and sharpness are being set. */
export interface MagnifierTool {
  /** Nothing before it was needed for the first time. */
  state: 'shown' | 'hidden' | undefined
  /** Whether it shows the photo without what is being set. */
  before: boolean
  /** Where it was put, as parts of the sides of the photo. */
  place: Point | undefined
  /** Shows it for a while. */
  show: () => void
  /** Shows it for as long as the pointer is down, and for a while. */
  hold: () => void
  put: (place: Point) => void
  /** Shows the photo as before for as long as the pointer is down. */
  peek: () => void
}

export function useMagnifier(): MagnifierTool {
  const [state, setState] = useState<MagnifierTool['state']>()
  const [before, setBefore] = useState(false)
  const [place, setPlace] = useState<Point>()
  const rest = useRef<ReturnType<typeof setTimeout>>(undefined)
  const holding = useRef<AbortController>(undefined)
  useEffect(
    () => () => {
      clearTimeout(rest.current)
      holding.current?.abort()
    },
    [],
  )

  const show = () => {
    clearTimeout(rest.current)
    setState('shown')
    if (!holding.current) rest.current = setTimeout(() => setState('hidden'), LINGER_MS)
  }
  const hold = () => {
    holding.current?.abort()
    const listener = new AbortController()
    holding.current = listener
    const end = () => {
      listener.abort()
      holding.current = undefined
      setBefore(false)
      show()
    }
    // The pointer may come up anywhere, or never when the window loses it.
    for (const event of ['pointerup', 'pointercancel', 'blur']) window.addEventListener(event, end, listener)
    show()
  }
  return {
    state,
    before,
    place,
    show,
    hold,
    put: (next) => {
      setPlace(next)
      show()
    },
    peek: () => {
      setBefore(true)
      hold()
    },
  }
}
