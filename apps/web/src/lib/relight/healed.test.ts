import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest'

import type { RetouchSpot } from '@/lib/api/schema.gen'
import { drawPicture } from '@/lib/color/local'
import { type Lut, LUT_SIZE } from '@/lib/color/lut'
import { sensorOf } from '@/lib/color/painter'
import { tableMaker } from '@/lib/color/tables'
import { areasFor, changedAreas, draw } from '@/lib/retouch/module'
import { requestChanges, requestSpots } from '@/lib/retouch/requests'
import { lightUnder, withRetouch } from '@/lib/retouch/retouched'
import { canvasOf, keepPixels } from '@/test/pixel-canvas'
import { apart, colorAt, pictureOf } from '@/test/scene'

import { rendering } from '../../../../../crates/color/raw-cases.json'
import retouchWasm from '../retouch/elea_web.wasm?url&inline'
// `mise run web:module` builds them.
import relightWasm from './elea_web.wasm?url&inline'
import { relightTable } from './module'

vi.mock('@/lib/retouch/requests')

// happy-dom loads nothing.
const instanceOf = async (url: string) => {
  const bytes = Uint8Array.from(atob(url.slice(url.indexOf(',') + 1)), (byte) => byte.charCodeAt(0))
  return (await WebAssembly.instantiate(bytes)).instance
}

let [relight, retouch]: WebAssembly.Instance[] = []
beforeAll(async () => {
  ;[relight, retouch] = await Promise.all([relightWasm, retouchWasm].map(instanceOf))
})
beforeEach(() => {
  keepPixels()
  vi.mocked(requestSpots).mockImplementation(async (drawing, read) =>
    draw(retouch, drawing, areasFor(retouch, drawing).map(read)),
  )
  vi.mocked(requestChanges).mockImplementation(async (size, before, after) =>
    changedAreas(retouch, size, before, after),
  )
})
afterEach(() => vi.restoreAllMocks())

const SIZE = { width: 200, height: 120 }
/** A sky with a lamp in it, burnt out in the photo and yellow in the light. */
const skyWith = (sky: number[], lamp?: number[]) =>
  pictureOf({
    field: 1,
    ...SIZE,
    areas: [
      { left: 0, top: 0, ...SIZE, colors: [sky, sky] },
      ...(lamp ? [{ left: 95, top: 55, width: 10, height: 10, colors: [lamp, lamp] }] : []),
    ],
  })
const [SKY, SKY_LIGHT] = [
  [150, 170, 200],
  [120, 135, 150],
]
const PHOTO = skyWith(SKY, [255, 255, 252])
const LIGHT = skyWith(SKY_LIGHT, [230, 210, 140])
const spot = (from: number[]): RetouchSpot => ({ radius: 0.05, pieces: [{ points: [[0.5, 0.3]], from }] })
const colours = { adjustments: { temperature: 60, exposure: -1.5, process: 2 }, raw: 1 }

function drawn(photo: ImageData | undefined, light: Lut['light']) {
  const lut = tableMaker()(colours, LUT_SIZE, SIZE, 'srgb', undefined, {
    rendering,
    table: (settings, size) => relightTable(relight, rendering, settings, 'srgb', size),
  })
  if (!lut || !photo) throw new Error('nothing to draw')
  drawPicture(lut, photo, { sensor: sensorOf({ ...lut, light }, SIZE) })
  return photo
}
const pixels = (canvas: HTMLCanvasElement) => canvas.getContext('2d')?.getImageData(0, 0, SIZE.width, SIZE.height)

it('leaves nothing of the light of what a spot covers, wherever its patch is dragged', async () => {
  const [photo, picture] = [canvasOf(PHOTO), canvasOf(LIGHT)]
  const bare = colorAt(drawn(pixels(canvasOf(skyWith(SKY))), canvasOf(skyWith(SKY_LIGHT))), [100, 60])
  for (const from of [
    [0.2, 0],
    [-0.15, 0.1],
  ]) {
    const healed = await withRetouch(photo, { retouch: [spot(from)] })
    const shown = async (light: Lut['light']) => colorAt(drawn(pixels(healed), light), [100, 60])
    expect(apart(await shown(picture), bare)).toBeGreaterThan(20)
    const under = await lightUnder(healed, { picture, rendering })
    expect(apart(await shown(under?.picture), bare)).toBeLessThanOrEqual(1)
  }
  expect(pixels(picture)?.data).toEqual(LIGHT.data)
})
