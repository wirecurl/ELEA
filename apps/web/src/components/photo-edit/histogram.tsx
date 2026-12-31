import { useMemo } from 'react'

import type { Vignette } from '@/lib/api/schema.gen'
import { brightnessMap } from '@/lib/color/brightness'
import { detailMap } from '@/lib/color/detail'
import { lightMap } from '@/lib/color/even'
import { BINS, histogram } from '@/lib/color/histogram'
import { drawPicture, needsBrightness, needsDetail, needsLight, needsTints } from '@/lib/color/local'
import type { Lut } from '@/lib/color/lut'
import { sensorOf } from '@/lib/color/painter'
import { tintMap } from '@/lib/color/tint'
import { drawVignette } from '@/lib/color/vignette'
import { m } from '@/paraglide/messages'

const HEIGHT = 24
const CHANNELS = ['fill-channel-red', 'fill-channel-green', 'fill-channel-blue']

/** How much of the whole photo is how bright in each channel, as `lut` draws it. */
export function Histogram({
  picture,
  lut,
  vignette,
}: {
  picture: ImageData
  lut: Lut | undefined
  vignette: Vignette | undefined
}) {
  const [hasLight, hasDetail, hasBrightness, hasTints] = [needsLight, needsDetail, needsBrightness, needsTints].map(
    (needs) => lut !== undefined && needs(lut),
  )
  const light = useMemo(() => (hasLight ? lightMap(picture) : undefined), [picture, hasLight])
  const detail = useMemo(() => (hasDetail ? detailMap(picture) : undefined), [picture, hasDetail])
  const brightness = useMemo(() => (hasBrightness ? brightnessMap(picture) : undefined), [picture, hasBrightness])
  const tints = useMemo(() => (hasTints ? tintMap(picture) : undefined), [picture, hasTints])
  const channels = useMemo(() => {
    if (!lut) return histogram(picture.data)
    const { width, height } = picture
    const data = new Uint8ClampedArray(picture.data)
    drawPicture(lut, { data, width, height }, { light, detail, brightness, tints, sensor: sensorOf(lut, picture) })
    if (vignette) drawVignette({ data, width, height }, vignette)
    return histogram(data)
  }, [picture, lut, vignette, light, detail, brightness, tints])
  return (
    <svg
      role="img"
      aria-label={m.edit_histogram()}
      viewBox={`0 0 ${BINS - 1} ${HEIGHT}`}
      preserveAspectRatio="none"
      className="isolate h-16 w-full shrink-0 rounded-md bg-muted lg:h-20"
    >
      {channels.map((channel, index) => (
        <path
          key={CHANNELS[index]}
          d={`M0 ${HEIGHT}${channel.map((part, bin) => `L${bin} ${(HEIGHT * (1 - part)).toFixed(2)}`).join('')}V${HEIGHT}Z`}
          className={`${CHANNELS[index]} opacity-80 mix-blend-multiply dark:mix-blend-screen`}
        />
      ))}
    </svg>
  )
}
