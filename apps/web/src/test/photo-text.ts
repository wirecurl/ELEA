import type { AssetTextLine } from '@/lib/api/schema.gen'

/** A straight line of text at a place in fractions of the photo, its words as wide as they have letters. */
export function textLine(
  text: string,
  { left, top, width, height } = { left: 0.1, top: 0.1, width: 0.5, height: 0.05 },
  found: readonly string[] = [],
): AssetTextLine {
  let at = 0
  return {
    corners: [
      { x: left, y: top },
      { x: left + width, y: top },
      { x: left + width, y: top + height },
      { x: left, y: top + height },
    ],
    goesOn: false,
    words: text.split(' ').map((word) => {
      const start = at / text.length
      at += word.length
      const end = at / text.length
      at += 1
      return { text: word, start, end, found: found.includes(word) }
    }),
  }
}
