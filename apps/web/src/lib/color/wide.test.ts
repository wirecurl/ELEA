import { expect, it } from 'vitest'

import type { Adjustments, Mask } from '@/lib/api/schema.gen'
import { apart, colorAt, inDisplayP3, lutOf, pictureOf } from '@/test/scene'

import { details, scene } from '../../../../../crates/color/detail-cases.json'
import { drawPicture } from './local'

const photo = pictureOf(scene)
const wide = inDisplayP3(photo)
const bright: Mask = {
  gradient: { from: [0, 0], to: [1, 1] },
  brightness: { low: 30, high: 70 },
  adjustments: { exposure: 1, clarity: 40 },
}

it.each<{ adjustments: Adjustments; masks?: Mask[] }>([
  { adjustments: { exposure: 0.5, contrast: 20 } },
  { adjustments: { evenLight: 80 } },
  { adjustments: { texture: 60, clarity: 50, dehaze: 60 } },
  { adjustments: { dehaze: -60 } },
  { adjustments: { exposure: -0.3 }, masks: [bright] },
])('a photo looks the same in either space with $adjustments', ({ adjustments, masks }) => {
  const [narrow, drawn] = [photo, wide].map((picture) => {
    const copy = { ...picture, data: picture.data.slice() }
    drawPicture(lutOf(adjustments, masks, photo, picture.colorSpace), copy)
    return copy
  })
  const expected = inDisplayP3(narrow)
  for (const [place] of details[0].pixels) {
    const [found, wanted] = [colorAt(drawn, place), colorAt(expected, place)]
    expect(apart(found, wanted), `${place.join()} is ${found.join()}, not ${wanted.join()}`).toBeLessThanOrEqual(3)
  }
})
