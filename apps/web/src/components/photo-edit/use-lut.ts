import { useEffect, useRef, useState } from 'react'

import type { Adjustments } from '@/lib/api/schema.gen'
import { FAST_LUT_SIZE, type Lut, LUT_SIZE } from '@/lib/color/lut'
import { needsDetail } from '@/lib/color/local'
import { requestLut } from '@/lib/color/luts'
import { findDetail } from '@/lib/color/painter'

/** How long nothing may move until the table is made as finely as on the server. */
const REST_MS = 200

/** What tables are for: settings as JSON, and the image that is drawn through them. */
interface Wanted {
  settings: string
  image: HTMLImageElement | undefined
}

/** Whether the image can be drawn through a table, for which its detail may have to be found first. */
async function isReady(lut: Lut, { image }: Wanted): Promise<boolean> {
  if (needsDetail(lut) && image) await findDetail(image)
  return !needsDetail(lut) || image !== undefined
}

/**
 * The table of settings that change while the user looks on: a coarse one at once, a fine one as soon as they rest.
 * Until there is one for new settings that `image` can be drawn through, the last one stays. `failed` when their look
 * cannot be drawn.
 */
export function useLut(adjustments: Adjustments, image: HTMLImageElement | undefined): Lut | 'failed' | undefined {
  // What comes last is no part of it.
  const settings = JSON.stringify({ ...adjustments, vignette: undefined, grain: undefined })
  const [lut, setLut] = useState<Lut | 'failed'>()
  const wanted = useRef<Wanted>(undefined)
  const busy = useRef(false)

  useEffect(() => {
    const now: Wanted = { settings, image }
    wanted.current = now
    /** Settings that came while one table was made are skipped but for the last ones. */
    const follow = async () => {
      if (busy.current) return
      busy.current = true
      let made: Wanted | undefined
      while (wanted.current !== undefined && wanted.current !== made) {
        made = wanted.current
        const coarse = await requestLut(JSON.parse(made.settings), FAST_LUT_SIZE, 'live')
        const ready = !coarse || (await isReady(coarse, made))
        if (wanted.current !== undefined && ready) setLut(coarse ?? 'failed')
      }
      busy.current = false
    }
    void follow()
    const rest = setTimeout(async () => {
      const fine = await requestLut(JSON.parse(settings), LUT_SIZE, 'rest')
      if (fine && (await isReady(fine, now)) && wanted.current === now) setLut(fine)
    }, REST_MS)
    return () => {
      clearTimeout(rest)
      wanted.current = undefined
    }
  }, [settings, image])

  return lut
}
