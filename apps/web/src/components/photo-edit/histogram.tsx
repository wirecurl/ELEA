import { useMemo } from 'react'

import { BINS, histogram } from '@/lib/color/histogram'
import { drawThrough, type Lut } from '@/lib/color/lut'
import { m } from '@/paraglide/messages'

const HEIGHT = 24
const CHANNELS = ['fill-channel-red', 'fill-channel-green', 'fill-channel-blue']

/** How much of the photo is how bright in each channel, as `lut` draws it. */
export function Histogram({ picture, lut }: { picture: ImageData; lut: Lut | undefined }) {
  const channels = useMemo(() => {
    if (!lut) return histogram(picture.data)
    const pixels = new Uint8ClampedArray(picture.data)
    drawThrough(lut, pixels)
    return histogram(pixels)
  }, [picture, lut])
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
