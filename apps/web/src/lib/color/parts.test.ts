import { expect, it } from 'vitest'

import type { Adjustments, Mask } from '@/lib/api/schema.gen'
import { lutOf, pictureOf } from '@/test/scene'

import { scene } from '../../../../../crates/color/detail-cases.json'
import { brightnessMap } from './brightness'
import { detailMap } from './detail'
import { lightMap } from './even'
import { finish } from './finish'
import type { Pixels } from './grid'
import { drawPicture } from './local'
import { subjectMap } from './subject'
import { tintMap } from './tint'

/** What is drawn of a part of a picture has to be what is there when all of it is drawn. */

const PART = { left: 37, top: 21, width: 50, height: 30 }

const cutFrom = ({ data, width }: Pixels): Pixels => ({
  data: Uint8ClampedArray.from({ length: 4 * PART.width * PART.height }, (_, index) => {
    const pixel = Math.floor(index / 4)
    const [column, row] = [PART.left + (pixel % PART.width), PART.top + Math.floor(pixel / PART.width)]
    return data[4 * (row * width + column) + (index % 4)]
  }),
  width: PART.width,
  height: PART.height,
})

const whole = pictureOf(scene)
const place = { width: whole.width, height: whole.height, left: PART.left, top: PART.top }
/** A subject whose edge goes through the part. */
const subject = {
  width: whole.width,
  height: whole.height,
  cells: Uint8Array.from({ length: whole.width * whole.height }, (_, cell) =>
    cell % whole.width < PART.left + PART.width / 2 ? 255 : 0,
  ),
}
/** The same photo without colours. */
const grey: Pixels = {
  ...whole,
  data: whole.data.map((_, index) => (index % 4 === 3 ? 255 : whole.data[index - (index % 4) + 1])),
}
const copy = ({ data, width, height }: Pixels): Pixels => ({ data: Uint8ClampedArray.from(data), width, height })

it('has the light and colour of the photo around it', () => {
  const adjustments: Adjustments = { evenLight: 80, texture: 60, clarity: 40, dehaze: 50 }
  const masks: Mask[] = [
    { gradient: { from: [0.2, 0.1], to: [0.8, 0.5] }, adjustments: { exposure: 1.5, clarity: -80 } },
    {
      circle: { centre: [0.5, 0.3], radii: [0.4, 0.2], feather: 70 },
      brightness: { low: 30, high: 80 },
      color: { red: 0, yellow: 5, tolerance: 80 },
      adjustments: { saturation: -100 },
    },
  ]
  const lut = lutOf(adjustments, masks, whole)
  const maps = {
    light: lightMap(whole),
    detail: detailMap(whole),
    brightness: brightnessMap(whole),
    tints: tintMap(whole),
  }
  const [drawn, part] = [copy(whole), cutFrom(whole)]
  drawPicture(lut, drawn, maps)
  drawPicture(lut, part, maps, place)
  expect(part.data).toEqual(cutFrom(drawn).data)
  expect(part.data).not.toEqual(cutFrom(whole).data)
})

it.each([
  ['a photo', whole],
  ['one in black and white', grey],
])('has the subject of %s where it is when all of it is drawn', (_, photo) => {
  const map = '0a'.repeat(32)
  const masks: Mask[] = [
    { subject: { map }, adjustments: { exposure: -2 } },
    { subject: { map }, inverted: true, brightness: { low: 30, high: 100 }, adjustments: { exposure: 1 } },
  ]
  const lut = lutOf({}, masks, photo, 'srgb', { [map]: subjectMap(photo, subject) })
  const maps = { brightness: brightnessMap(photo) }
  const [drawn, part] = [copy(photo), cutFrom(photo)]
  drawPicture(lut, drawn, maps)
  drawPicture(lut, part, maps, place)
  expect(part.data).toEqual(cutFrom(drawn).data)
  const change = (column: number) => {
    const at = 4 * (15 * PART.width + column)
    return part.data[at] - cutFrom(photo).data[at]
  }
  expect(Math.sign(change(2))).toBe(-1)
  expect(change(PART.width - 3)).toBeGreaterThanOrEqual(0)
})

it.each([{ grain: { amount: 90, size: 70, roughness: 60 } }, { vignette: { amount: -90, roundness: 60 } }])(
  'has the end of the photo around it with %o',
  (adjustments: Adjustments) => {
    const [drawn, part] = [copy(whole), cutFrom(whole)]
    finish(drawn, adjustments)
    finish(part, adjustments, undefined, place)
    expect(part.data).toEqual(cutFrom(drawn).data)
    expect(part.data).not.toEqual(cutFrom(whole).data)
  },
)
