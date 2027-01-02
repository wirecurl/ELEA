import { oklab } from './color'
import type { Pixels } from './grid'
import { apply, decode, type Rgb, TO_WORKING } from './space'
import { type Subject, subjectIn } from './subject'

/*
 * What the sky of a photo looks like, for choosing what may be done with it. What the numbers mean is told in the crate
 * `elea-color` (`sky.rs`), which this follows. It is tested against `improvement-cases.json` of the crate `elea-editing`.
 */

const SKY = Math.fround(0.6)
const LOST = 245
const BLUE = { hues: [200, 290], least: 0.03 } as const
const WARM = { hues: [15, 105], least: 0.05 } as const
const LEVEL = 1e-9

/** The sky of a photo in numbers. Shares go from 0 to 1. */
export interface SkyTones {
  lightness: number
  clouds: number
  chroma: number
  red: number
  yellow: number
  blue: number
  warm: number
  lost: number
}

/** A pixel of the sky: its colour in Oklab, and where it is in parts of the longer side. */
interface Spot {
  lab: Rgb
  place: readonly [number, number]
  isLost: boolean
}

const LIGHT = Array.from({ length: 256 }, (_, level) => decode(level / 255))

/** Reads a small copy of the whole photo in sRGB without its edit. `undefined` when nothing of it is clearly sky. */
export function skyTones(picture: Pixels, sky: Subject): SkyTones | undefined {
  const spots = spotsOf(picture, sky)
  if (spots.length === 0) return undefined
  const mean = (value: (spot: Spot) => number) => spots.reduce((sum, spot) => sum + value(spot), 0) / spots.length
  const share = ({ hues, least }: typeof BLUE | typeof WARM) =>
    mean(({ lab: [, red, yellow] }) => {
      const hue = ((Math.atan2(yellow, red) * 180) / Math.PI + 360) % 360
      return Math.hypot(red, yellow) > least && hues[0] < hue && hue < hues[1] ? 1 : 0
    })
  const lightness = Float64Array.from(spots, ({ lab }) => lab[0]).sort()
  return {
    lightness: lightness[Math.floor(lightness.length / 2)],
    clouds: unevenness(mean),
    chroma: mean(({ lab }) => Math.hypot(lab[1], lab[2])),
    red: mean(({ lab }) => lab[1]),
    yellow: mean(({ lab }) => lab[2]),
    blue: share(BLUE),
    warm: share(WARM),
    lost: mean(({ isLost }) => (isLost ? 1 : 0)),
  }
}

/** The colours of a picture in sRGB in Oklab. */
export const coloursOf = ({ data, width, height }: Pixels): Rgb[] =>
  Array.from({ length: width * height }, (_, index) => {
    const [red, green, blue] = data.subarray(4 * index, 4 * index + 3)
    return oklab(apply(TO_WORKING.srgb, [LIGHT[red], LIGHT[green], LIGHT[blue]]))
  })

function spotsOf({ data, width, height }: Pixels, sky: Subject): Spot[] {
  const long = Math.max(width, height)
  const spots: Spot[] = []
  const colours = coloursOf({ data, width, height })
  for (const [index, part] of subjectIn(sky, { width, height }).entries()) {
    if (part <= SKY) continue
    spots.push({
      lab: colours[index],
      place: [((index % width) + 0.5) / long, (Math.floor(index / width) + 0.5) / long],
      isLost: Math.min(...data.subarray(4 * index, 4 * index + 3)) >= LOST,
    })
  }
  return spots
}

/** The deviation of the lightness from the plane that fits it best. */
function unevenness(mean: (value: (spot: Spot) => number) => number): number {
  const lightness = mean(({ lab }) => lab[0])
  const [x, y] = [mean(({ place }) => place[0]), mean(({ place }) => place[1])]
  const across = mean(({ place }) => (place[0] - x) ** 2) + LEVEL
  const down = mean(({ place }) => (place[1] - y) ** 2) + LEVEL
  const skew = mean(({ place }) => (place[0] - x) * (place[1] - y))
  const toRight = mean(({ place, lab }) => (place[0] - x) * (lab[0] - lightness))
  const toBottom = mean(({ place, lab }) => (place[1] - y) * (lab[0] - lightness))
  const whole = across * down - skew * skew
  const slopes = [(down * toRight - skew * toBottom) / whole, (across * toBottom - skew * toRight) / whole]
  return Math.sqrt(
    mean(({ place, lab }) => (lab[0] - lightness - slopes[0] * (place[0] - x) - slopes[1] * (place[1] - y)) ** 2),
  )
}
