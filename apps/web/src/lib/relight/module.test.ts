// @vitest-environment node
import { beforeAll, describe, expect, it } from 'vitest'

import type { Adjustments, Mask } from '@/lib/api/schema.gen'
import { detailMap } from '@/lib/color/detail'
import { lightMap } from '@/lib/color/even'
import { drawPicture } from '@/lib/color/local'
import { FAST_LUT_SIZE, type Lut, LUT_SIZE, SMALL_LUT_SIZE } from '@/lib/color/lut'
import { type Relighter, tableMaker } from '@/lib/color/tables'
import { apart, colorAt, pictureOf } from '@/test/scene'

import { cases, picture, rendering, sensor } from '../../../../../crates/color/raw-cases.json'
// `mise run web:module` builds it.
import instantiate from './elea_web.wasm?init'
import { relightTable } from './module'

describe('the light of the sensor', () => {
  const photo = pictureOf(picture)
  const maps = { light: lightMap(photo), detail: detailMap(photo), sensor: pictureOf(sensor) }
  let relighter: Relighter
  let instance: WebAssembly.Instance
  beforeAll(async () => {
    instance = await instantiate()
    relighter = {
      rendering,
      table: (settings, size) => relightTable(instance, rendering, settings, 'srgb', size),
    }
  })

  const draw = (lut: Lut | undefined) => {
    if (!lut) throw new Error('there is no look')
    const drawn = { ...photo, data: photo.data.slice() }
    drawPicture(lut, drawn, maps)
    return drawn
  }

  it.each(cases)('is used as on the server: $adjustments with $masks', (each) => {
    const { adjustments, masks, pixels } = each
    const colours = { adjustments, masks, raw: 1 }
    const drawn = draw(tableMaker()(colours, LUT_SIZE, photo, 'srgb', undefined, relighter))
    // The tables of masks have fewer steps here.
    const most = masks.length > 0 ? 3 : 2
    for (const [place, expected] of pixels) {
      const color = colorAt(drawn, place)
      expect(apart(color, expected), `${place.join()}: ${color.join()} for ${expected.join()}`).toBeLessThanOrEqual(
        most,
      )
    }
  })

  it.each(cases)(
    'is shown on the move nearly as it comes to rest: $adjustments with $masks',
    ({ adjustments, masks }) => {
      const make = tableMaker()
      const [quick, fine] = [SMALL_LUT_SIZE, LUT_SIZE].map(
        (size) => draw(make({ adjustments, masks, raw: 1 }, size, photo, 'srgb', undefined, relighter)).data,
      )
      const off = quick.map((level, index) => Math.abs(level - fine[index])).sort()
      expect(off[Math.floor(off.length * 0.99)]).toBeLessThanOrEqual(8)
    },
  )

  it('changes nothing about what does not ask for it', () => {
    const make = tableMaker()
    const adjustments = { contrast: 20, exposure: 1, process: 2, clarity: 10 }
    const [lit, plain] = [relighter, undefined].map((light) =>
      make({ adjustments, raw: light && 1 }, FAST_LUT_SIZE, photo, 'srgb', undefined, light),
    )
    expect(lit?.relight).toBeUndefined()
    expect(lit).toEqual(plain)
  })

  it('is only made anew when what it depends on changes', () => {
    let made = 0
    const counting: Relighter = {
      rendering,
      table: (settings, size) => {
        made += 1
        return relighter.table(settings, size)
      },
    }
    const make = tableMaker()
    const masks: Mask[] = [{ circle: { centre: [0.5, 0.3], radii: [0.2, 0.2], feather: 50 }, adjustments: { tint: 9 } }]
    const table = (adjustments: Adjustments) =>
      make({ adjustments, masks, raw: 1 }, FAST_LUT_SIZE, photo, 'srgb', undefined, counting)
    table({ temperature: 30 })
    expect(made).toBe(2)
    table({ temperature: 30, contrast: 5 })
    expect(made).toBe(2)
    table({ temperature: 31, contrast: 5 })
    expect(made).toBe(4)
  })

  it('without its table is drawn as near as the picture allows', () => {
    const make = tableMaker()
    const [near, picture] = [
      { raw: 1, adjustments: { temperature: -70 } },
      { adjustments: { temperature: -70 - 80 * 0.6 ** 2 } },
    ].map((colours) => make(colours, FAST_LUT_SIZE, photo, 'srgb'))
    expect(near?.relight).toBeUndefined()
    expect(near?.values).toEqual(picture?.values)
  })

  it('refuses what it cannot read, and goes on with the next', () => {
    const settings = { temperature: 30 }
    expect(() => relightTable(instance, {}, settings, 'srgb', 17)).toThrow()
    expect(() => relightTable(instance, rendering, { exposure: 1 }, 'srgb', 17)).toThrow()
    expect(() => relightTable(instance, rendering, settings, 'srgb', 1)).toThrow()
    const { size, shaper, values } = relightTable(instance, rendering, settings, 'display-p3', 17)
    expect([size, shaper.length, values.length]).toEqual([17, 257, 3 * 17 ** 3])
    expect(values.every((value) => value > 0 && value <= 16)).toBe(true)
  })
})
