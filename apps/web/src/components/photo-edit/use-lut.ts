import { useEffect, useRef, useState } from 'react'

import { withoutDetail } from '@/lib/adjustments'
import { FAST_LUT_SIZE, type Lut, LUT_SIZE } from '@/lib/color/lut'
import { type Lane, requestLut } from '@/lib/color/luts'
import { findMaps, sizeOf, type Source } from '@/lib/color/painter'
import { spaceOf } from '@/lib/color/source-space'
import type { Colours } from '@/lib/color/tables'
import type { SensorLight } from '@/lib/relight/light'
import { lightUnder } from '@/lib/retouch/retouched'

/** How long nothing may move until the table is made as finely as on the server. */
const REST_MS = 200

/** What tables are for: light and colour as JSON, the picture that is drawn through them, and the light behind it. */
interface Wanted {
  settings: string
  picture: Source
  light?: SensorLight
}

/** A table, and the picture that it can be drawn with. */
interface Made {
  lut: Lut | 'failed'
  picture: Source
}

async function make({ settings, picture, light }: Wanted, size: number, lane: Lane): Promise<Lut | undefined> {
  const colours: Colours = JSON.parse(settings)
  const under = colours.raw && light ? await lightUnder(picture, light) : undefined
  return requestLut(colours, size, sizeOf(picture), spaceOf(picture), lane, under)
}

/**
 * The table of settings that change while the user looks on: a coarse one at once, a fine one as soon as they rest.
 * Until there is one for new settings or a new picture that this can be drawn through, the last ones stay. `failed` when
 * their look cannot be drawn.
 */
export function useLut(
  { adjustments, masks, raw }: Colours,
  picture: Source | undefined,
  light?: SensorLight,
): Made | undefined {
  // What comes last is no part of it, and what comes first is in the picture.
  const developed = { ...withoutDetail(adjustments), vignette: undefined, grain: undefined }
  const settings = JSON.stringify({ adjustments: developed, masks, raw })
  const [shown, setShown] = useState<Made>()
  const wanted = useRef<Wanted>(undefined)
  const busy = useRef(false)

  useEffect(() => {
    if (!picture) return
    const now: Wanted = { settings, picture, light }
    wanted.current = now
    /** Settings that came while one table was made are skipped but for the last ones. */
    const follow = async () => {
      if (busy.current) return
      busy.current = true
      let made: Wanted | undefined
      while (wanted.current !== undefined && wanted.current !== made) {
        made = wanted.current
        const coarse = await make(made, FAST_LUT_SIZE, 'live')
        if (coarse) await findMaps(made.picture, coarse)
        if (wanted.current !== undefined) setShown({ lut: coarse ?? 'failed', picture: made.picture })
      }
      busy.current = false
    }
    void follow()
    const rest = setTimeout(async () => {
      const fine = await make(now, LUT_SIZE, 'rest')
      if (fine) await findMaps(picture, fine)
      if (fine && wanted.current === now) setShown({ lut: fine, picture })
    }, REST_MS)
    return () => {
      clearTimeout(rest)
      wanted.current = undefined
    }
  }, [settings, picture, light])

  return shown
}
