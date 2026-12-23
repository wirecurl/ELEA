import type { Advances } from './photo-text'

/** The size of the font texts are measured at; what comes out scales with it. */
export const MEASURED_AT = 100

/** About as wide as a letter is, where there is no canvas to measure with. */
const GUESSED = 0.5 * MEASURED_AT

let canvas: CanvasRenderingContext2D | null | undefined

/** How wide the app's font sets `text` at {@link MEASURED_AT} pixels. */
export function textWidth(text: string): number {
  canvas ??= document.createElement('canvas').getContext('2d')
  if (!canvas) return text.length * GUESSED
  canvas.font = `${MEASURED_AT}px ${getComputedStyle(document.documentElement).fontFamily}`
  return canvas.measureText(text).width
}

export const textAdvances: Advances = (text) =>
  Array.from({ length: text.length }, (_, index) => textWidth(text.slice(0, index + 1)))
