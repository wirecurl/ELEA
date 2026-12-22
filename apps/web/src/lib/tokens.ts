/** The design tokens of `index.css`, read where an animation is started from script. */

/** A duration as CSS writes it, in milliseconds: `360ms`, or `.36s` once minified. Anything else is none. */
export function parseDuration(value: string): number {
  const text = value.trim()
  const number = Number.parseFloat(text)
  if (!Number.isFinite(number) || number < 0) return 0
  if (text.endsWith('ms')) return number
  return text.endsWith('s') ? number * 1000 : 0
}

const token = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim()

/** The duration token `name` in milliseconds. */
export const durationToken = (name: string) => parseDuration(token(name))

/** The easing token `name`, or `ease-out` where it is missing. */
export const easingToken = (name: string) => token(name) || 'ease-out'
