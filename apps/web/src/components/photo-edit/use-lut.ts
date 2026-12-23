import { useEffect, useRef, useState } from 'react'

import type { Adjustments } from '@/lib/api/schema.gen'
import { FAST_LUT_SIZE, type Lut, LUT_SIZE } from '@/lib/color/lut'
import { requestLut } from '@/lib/color/luts'

/** How long nothing may move until the table is made as finely as on the server. */
const REST_MS = 200

/**
 * The table of settings that change while the user looks on: a coarse one at once, a fine one as soon as they rest.
 * Until there is one for new settings the last one stays. `failed` when their look cannot be drawn.
 */
export function useLut(adjustments: Adjustments): Lut | 'failed' | undefined {
  const key = JSON.stringify(adjustments)
  const [lut, setLut] = useState<Lut | 'failed'>()
  const wanted = useRef<string>(undefined)
  const busy = useRef(false)

  useEffect(() => {
    wanted.current = key
    /** Settings that came while one table was made are skipped but for the last ones. */
    const follow = async () => {
      if (busy.current) return
      busy.current = true
      let made: string | undefined
      while (wanted.current !== undefined && wanted.current !== made) {
        made = wanted.current
        const next: Adjustments = JSON.parse(made)
        const coarse = await requestLut(next, FAST_LUT_SIZE, 'live')
        if (wanted.current !== undefined) setLut(coarse ?? 'failed')
      }
      busy.current = false
    }
    void follow()
    const rest = setTimeout(async () => {
      const settings: Adjustments = JSON.parse(key)
      const fine = await requestLut(settings, LUT_SIZE, 'background')
      if (fine && wanted.current === key) setLut(fine)
    }, REST_MS)
    return () => {
      clearTimeout(rest)
      wanted.current = undefined
    }
  }, [key])

  return lut
}
