import { describe, expect, it } from 'vitest'

import type { Mask, MaskSubject } from '@/lib/api/schema.gen'

import { laid, skies, starts } from '../../../../crates/editing/improvement-cases.json'
import { skyTones, type SkyTones } from './color/sky'
import { IMPROVEMENTS, improvementIn, type Laying, startOn, withImprovement } from './improvements'
import { tidyMask } from './masks'

/** As it is read from an answer of the server. */
const read = <T>(value: unknown): T => value as T

describe('improvements of the sky', () => {
  it.each(laid)('are laid on and told as on the server: $name', ({ raw, masks, sky, next, before, ...then }) => {
    const [all, subject] = [read<Mask[]>(masks), read<MaskSubject>(sky)]
    const found = improvementIn(all, raw)
    expect(found && { improvement: found.improvement, strength: found.strength }).toEqual(before ?? undefined)
    const made = withImprovement(all, read<Laying | null>(next) ?? undefined, subject, raw)
    if (then.full !== undefined) expect(made).toBe(then.full)
    else expect(made).toEqual(read<Mask[]>(then.result).map(tidyMask))
  })

  it.each(starts)('begin as strong as on the server: $name', ({ tones, starts: expected }) => {
    expect(Object.fromEntries(IMPROVEMENTS.map((name) => [name, startOn(name, tones)]))).toEqual(expected)
  })

  it.each(skies)('see the same in a sky: $name', ({ size: [width, height], pixels, map, tones }) => {
    const data = new Uint8ClampedArray(4 * width * height)
    for (let index = 0; index < width * height; index += 1) data.set(pixels.slice(3 * index, 3 * index + 3), 4 * index)
    const [across, down] = map.size
    const found = skyTones({ data, width, height }, { width: across, height: down, cells: Uint8Array.from(map.cells) })
    for (const [name, value] of Object.entries(tones))
      expect(found?.[name as keyof SkyTones], name).toBeCloseTo(value, 6)
  })

  it('see none where nothing is clearly sky', () => {
    const picture = { data: new Uint8ClampedArray(16).fill(200), width: 2, height: 2 }
    expect(skyTones(picture, { width: 2, height: 2, cells: new Uint8Array(4).fill(100) })).toBeUndefined()
  })

  it.each([undefined, 1])('are told apart at every strength, from base %s', (raw) => {
    const sky: MaskSubject = { map: '5b'.repeat(32), kind: 'sky' }
    for (const improvement of IMPROVEMENTS) {
      for (let strength = 1; strength <= 100; strength += 1) {
        const made = withImprovement([], { improvement, strength }, sky, raw)
        expect(typeof made === 'string' ? made : improvementIn(made, raw)).toMatchObject({ improvement, strength })
      }
    }
  })
})
