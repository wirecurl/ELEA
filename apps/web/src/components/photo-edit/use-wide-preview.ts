import { useEffect, useRef, useState } from 'react'

import { uneditedWidePreviewUrl } from '@/lib/api/endpoints'
import { useMadePicture } from '@/lib/made-picture'
import { holdsWide, loadWidePreview } from '@/lib/wide-preview'

import { watchHands } from './hands'

/**
 * The preview of the photo with this `id` in the colours the server draws from, if the file of this `version` has more
 * than sRGB. It is only there once no pointer and no key is down: what a slider moves must not change by itself.
 */
export function useWidePreview(id: string, version: string | undefined): HTMLCanvasElement | undefined {
  const [preview, setPreview] = useState<HTMLCanvasElement>()
  const whenLetGo = useRef<(then: () => void) => void>(undefined)
  const url = version && holdsWide() ? uneditedWidePreviewUrl(id, version) : undefined
  // Without one, as for a photo in sRGB or from a server that makes none, the usual preview will do.
  const wanted = useMadePicture(url).data ? url : undefined
  // Before it is there: a slider may be held since then.
  useEffect(() => {
    const ending = new AbortController()
    whenLetGo.current = watchHands(ending.signal)
    return () => ending.abort()
  }, [])
  useEffect(() => {
    if (!wanted) return
    const ending = new AbortController()
    void loadWidePreview(wanted, ending.signal).then((found) => {
      if (found) whenLetGo.current?.(() => setPreview(found))
    })
    return () => ending.abort()
  }, [wanted])
  return preview
}
