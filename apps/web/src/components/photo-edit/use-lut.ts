import { useEffect, useRef, useState } from 'react'

import { FAST_LUT_SIZE, type Lut, LUT_SIZE } from '@/lib/color/lut'
import { type Lane, requestLut } from '@/lib/color/luts'
import { findMaps } from '@/lib/color/painter'
import type { Colours } from '@/lib/color/tables'

/** How long nothing may move until the table is made as finely as on the server. */
const REST_MS = 200

/** What tables are for: light and colour as JSON, and the image that is drawn through them. */
interface Wanted {
  settings: string
  image: HTMLImageElement
}

const make = ({ settings, image }: Wanted, size: number, lane: Lane) =>
  requestLut(JSON.parse(settings), size, { width: image.naturalWidth, height: image.naturalHeight }, lane)

/**
 * The table of settings that change while the user looks on: a coarse one at once, a fine one as soon as they rest.
 * Until there is one for new settings that `image` can be drawn through, the last one stays. `failed` when their look
 * cannot be drawn.
 */
export function useLut(
  { adjustments, masks }: Colours,
  image: HTMLImageElement | undefined,
): Lut | 'failed' | undefined {
  // What comes last is no part of it.
  const settings = JSON.stringify({ adjustments: { ...adjustments, vignette: undefined, grain: undefined }, masks })
  const [lut, setLut] = useState<Lut | 'failed'>()
  const wanted = useRef<Wanted>(undefined)
  const busy = useRef(false)

  useEffect(() => {
    if (!image) return
    const now: Wanted = { settings, image }
    wanted.current = now
    /** Settings that came while one table was made are skipped but for the last ones. */
    const follow = async () => {
      if (busy.current) return
      busy.current = true
      let made: Wanted | undefined
      while (wanted.current !== undefined && wanted.current !== made) {
        made = wanted.current
        const coarse = await make(made, FAST_LUT_SIZE, 'live')
        if (coarse) await findMaps(made.image, coarse)
        if (wanted.current !== undefined) setLut(coarse ?? 'failed')
      }
      busy.current = false
    }
    void follow()
    const rest = setTimeout(async () => {
      const fine = await make(now, LUT_SIZE, 'rest')
      if (fine) await findMaps(image, fine)
      if (fine && wanted.current === now) setLut(fine)
    }, REST_MS)
    return () => {
      clearTimeout(rest)
      wanted.current = undefined
    }
  }, [settings, image])

  return lut
}
