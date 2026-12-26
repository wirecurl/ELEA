import { MAX_EXPOSURE } from '@/lib/adjustments'
import { wheelColor } from '@/lib/color/color'
import type { Rgb } from '@/lib/color/space'

/** In stops. */
export const EXPOSURE_RANGE = { min: -MAX_EXPOSURE, max: MAX_EXPOSURE, step: 0.05, largeStep: 0.5 }

export const css = (color: Rgb, part = 1) =>
  `rgb(${color.map((channel) => Math.round((0.55 + (channel - 0.55) * part) * 255)).join(' ')})`
export const gradient = (...colors: string[]) => `linear-gradient(to right, ${colors.join(', ')})`

/** What the ends of the sliders stand for, in the colours of a photo. */
export const TRACKS = {
  temperature: gradient(css(wheelColor(215), 0.7), css(wheelColor(0), 0), css(wheelColor(45), 0.8)),
  tint: gradient(css(wheelColor(120), 0.6), css(wheelColor(0), 0), css(wheelColor(300), 0.6)),
  vibrance: undefined,
  saturation: undefined,
}
