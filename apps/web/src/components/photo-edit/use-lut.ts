import { useEffect, useRef, useState } from 'react'

import { withoutDetail } from '@/lib/adjustments'
import { FAST_LUT_SIZE, type Lut, LUT_SIZE } from '@/lib/color/lut'
import { type Lane, requestLut } from '@/lib/color/luts'
import { sizeOf, type Source, withMaps } from '@/lib/color/painter'
import { spaceOf } from '@/lib/color/source-space'
import type { Colours } from '@/lib/color/tables'
import type { SensorLight } from '@/lib/relight/light'
import { lightUnder } from '@/lib/retouch/retouched'

/** How long nothing may move until the table is made as finely as on the server. */
const REST_MS = 200

/** What tables are for: light and colour as JSON, the picture that is drawn through them, and the light behind it. */
interface Wanted {
  assetId: string
  settings: string
  picture: Source
  light?: SensorLight
}

/** A table, and the picture that it can be drawn with. */
interface Made {
  /** Missing when it cannot be drawn. */
  lut?: Lut
  /** What of it cannot be had then. */
  missing?: 'look' | 'subject'
  picture: Source
}

async function make({ assetId, settings, picture, light }: Wanted, size: number, lane: Lane): Promise<Made> {
  const colours: Colours = JSON.parse(settings)
  const under = colours.raw && light ? await lightUnder(picture, light) : undefined
  const lut = await requestLut(colours, size, sizeOf(picture), spaceOf(picture), lane, under)
  if (!lut) return { missing: 'look', picture }
  return withMaps(picture, lut, assetId).then(
    (lut) => ({ lut, picture }),
    () => ({ missing: 'subject', picture }),
  )
}

/**
 * The table of settings that change while the user looks on: a coarse one at once, a fine one as soon as they rest.
 * Until there is one for new settings or a new picture that this can be drawn through, the last ones stay. `retry` asks
 * again for what is missing.
 */
export function useLut(
  assetId: string,
  { adjustments, masks, raw }: Colours,
  picture: Source | undefined,
  light?: SensorLight,
): { made: Made | undefined; retry: () => void } {
  // What comes last is no part of it, and what comes first is in the picture.
  const developed = { ...withoutDetail(adjustments), vignette: undefined, grain: undefined }
  const settings = JSON.stringify({ adjustments: developed, masks, raw })
  const [shown, setShown] = useState<Made>()
  const [tries, setTries] = useState(0)
  const wanted = useRef<Wanted>(undefined)
  const busy = useRef(false)

  useEffect(() => {
    if (!picture) return
    const now: Wanted = { assetId, settings, picture, light }
    wanted.current = now
    /** Settings that came while one table was made are skipped but for the last ones. */
    const follow = async () => {
      if (busy.current) return
      busy.current = true
      let made: Wanted | undefined
      while (wanted.current !== undefined && wanted.current !== made) {
        made = wanted.current
        const coarse = await make(made, FAST_LUT_SIZE, 'live')
        if (wanted.current !== undefined) setShown(coarse)
      }
      busy.current = false
    }
    void follow()
    const rest = setTimeout(async () => {
      const fine = await make(now, LUT_SIZE, 'rest')
      if (fine.lut && wanted.current === now) setShown(fine)
    }, REST_MS)
    return () => {
      clearTimeout(rest)
      wanted.current = undefined
    }
  }, [assetId, settings, picture, light, tries])

  return { made: shown, retry: () => setTries((count) => count + 1) }
}
