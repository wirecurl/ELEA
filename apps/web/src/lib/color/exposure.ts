import { decode, encode, luminance, type Rgb } from './space'

/*
 * Exposure as if the camera had caught more or less light. Why and how is told in the crate `elea-color`
 * (`exposure.rs`), which this follows and whose `cases.json` it is tested against.
 */

const MIDDLE = 0.47
const TOE = 0.01
const TOE_START = 0.006
const KEPT = 0.2
const STEPS = 1024
const APART = 1e-6
const ROUNDS = 4

/** The light that the curve of a camera shows so. `white` is what it shows as white. */
function lightOf(shown: number, toe: number, white: number): number {
  const caught = (part: number) => MIDDLE * (part + (toe * part) / (part + TOE_START))
  return caught(shown) / (1 - (1 - caught(1) / white) * shown ** 4)
}

/** A number of stops as a function of a colour of linear light, none of it below 0; `undefined` for none. */
export function exposed(stops: number): ((color: Rgb) => Rgb) | undefined {
  if (stops === 0) return undefined
  const gain = 2 ** stops
  const toe = stops > 0 ? TOE : 0
  const white = Math.max(gain, 1)
  // Encoded light after it by encoded light before, from black to white, and one more.
  const curve = new Float64Array(STEPS + 2)
  let shown = 0
  for (let step = 0; step < curve.length; step += 1) {
    const light = lightOf(Math.min(decode(step / STEPS), 1), toe, 1) * gain
    // By Newton's method from what the step before is shown as.
    for (let round = 0; round < ROUNDS; round += 1) {
      const here = lightOf(shown, toe, white)
      const slope = (lightOf(shown + APART, toe, white) - here) / APART
      shown = Math.min(Math.max(shown - (here - light) / slope, 0), 1)
    }
    curve[step] = encode(shown)
  }
  const of = (light: number) => {
    const place = encode(light) * STEPS
    const index = Math.min(Math.floor(place), STEPS)
    return decode(curve[index] + (curve[index + 1] - curve[index]) * (place - Math.floor(place)))
  }
  return ([r, g, b]) => {
    const color: Rgb = [Math.min(r, 1), Math.min(g, 1), Math.min(b, 1)]
    const high = Math.max(...color)
    if (high <= 0) return color
    if (stops < 0) {
      const light = (high + luminance(color)) / 2
      const part = of(light) / light
      return [color[0] * part, color[1] * part, color[2] * part]
    }
    const low = Math.min(...color)
    const bright = of(high)
    if (high <= low) return [bright, bright, bright]
    const dim = of(low) * (1 - KEPT) + ((low * bright) / high) * KEPT
    const scale = (bright - dim) / (high - low)
    return [dim + (color[0] - low) * scale, dim + (color[1] - low) * scale, dim + (color[2] - low) * scale]
  }
}
