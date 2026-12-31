import { detailOf } from '@/lib/adjustments'
import type { Adjustments } from '@/lib/api/schema.gen'
import { drawnIn, sizeOf, type Source } from '@/lib/color/painter'
import { alike } from '@/lib/color/source-space'
import type { Rect } from '@/lib/photo-edit'
import { COLOURS, spottedAs } from '@/lib/retouch/retouched'

import { readFor } from './area'
import type { Amounts } from './module'
import { requestDetail } from './requests'

/** The sides of the parts that are drawn at once. */
const TILE = 768

/** Where parts of that length begin, and how long they are. */
const starts = (first: number, length: number) =>
  Array.from({ length: Math.ceil(length / TILE) }, (_, index) => {
    const start = index * TILE
    return [first + start, Math.min(TILE, length - start)] as const
  })

/**
 * What is `within` a picture, with less noise and sharper. The picture is `scale` times as large as its file and begins at
 * a multiple of 16 in it.
 */
export async function drawDetailed(
  picture: HTMLCanvasElement,
  within: Rect,
  amounts: Amounts,
  scale: number,
): Promise<HTMLCanvasElement> {
  const drawn = document.createElement('canvas')
  drawn.width = within.width
  drawn.height = within.height
  const from = picture.getContext('2d', COLOURS)
  const context = drawn.getContext('2d', { ...COLOURS, willReadFrequently: true })
  if (!from || !context) throw new Error('no canvas for the photo')
  const tiles = starts(within.top, within.height).flatMap(([top, height]) =>
    starts(within.left, within.width).map(([left, width]) => ({ left, top, width, height })),
  )
  await Promise.all(
    tiles.map(async (tile) => {
      const [left, across] = readFor(tile.left, tile.width, picture.width)
      const [top, down] = readFor(tile.top, tile.height, picture.height)
      const { data, width, height, colorSpace } = from.getImageData(left, top, across, down)
      const pixels = new Uint8ClampedArray(data)
      const result = await requestDetail({ ...amounts, scale, picture: { data: pixels, width, height } })
      context.putImageData(
        new ImageData(result, width, height, { colorSpace }),
        left - within.left,
        top - within.top,
        tile.left - left,
        tile.top - top,
        tile.width,
        tile.height,
      )
    }),
  )
  return drawn
}

/** Pictures whose pixels can be read again and again. */
const readable = new WeakMap<Source, HTMLCanvasElement>()

/** The photo in a picture of all of it with less noise and sharper, if `settings` have that; `width` is that of its file. */
export async function withDetail<S extends Source>(
  source: S,
  settings: Adjustments,
  width: number,
): Promise<S | HTMLCanvasElement> {
  const amounts = detailOf(settings)
  if (!amounts) return source
  const size = sizeOf(source)
  const picture = readable.get(source) ?? drawnIn(source, size, COLOURS)
  readable.set(source, picture)
  const drawn = await drawDetailed(picture, { left: 0, top: 0, ...size }, amounts, size.width / width)
  return spottedAs(alike(drawn, source), source)
}
