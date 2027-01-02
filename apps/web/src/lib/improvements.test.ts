import { describe, expect, it } from 'vitest'

import type { Mask, MaskSubject } from '@/lib/api/schema.gen'

import { laid, skies, starts, subjects, subjectStarts } from '../../../../crates/editing/improvement-cases.json'
import { skyTones, type SkyTones } from './color/sky'
import type { Subject } from './color/subject'
import { subjectTones } from './color/surroundings'
import {
  type Improved,
  improvementChanges,
  improvementIn,
  IMPROVEMENTS,
  type Laying,
  type Starts,
  startsOnSky,
  startsOnSubject,
  withImprovement,
} from './improvements'
import { tidyMask } from './masks'

/** As it is read from an answer of the server. */
const read = <T>(value: unknown): T => value as T

const values = (starts: Starts) => Object.fromEntries(starts.map(({ improvement, start }) => [improvement, start]))

interface Picture {
  size: number[]
  pixels: number[]
  map: { size: number[]; cells: number[] }
}
function pictureOf({ size: [width, height], pixels, map }: Picture) {
  const data = new Uint8ClampedArray(4 * width * height)
  for (let index = 0; index < width * height; index += 1) data.set(pixels.slice(3 * index, 3 * index + 3), 4 * index)
  const subject: Subject = { width: map.size[0], height: map.size[1], cells: Uint8Array.from(map.cells) }
  return [{ data, width, height }, subject] as const
}

describe('improvements', () => {
  it.each(laid)('are laid on and told as on the server: $name', ({ raw, masks, next, before, ...then }) => {
    const [all, subject] = [read<Mask[]>(masks), read<MaskSubject>(then.subject)]
    const found = improvementIn(all, subject.kind === 'sky' ? 'sky' : 'subject', raw)
    expect(found && { improvement: found.improvement, strength: found.strength }).toEqual(before ?? undefined)
    const made = withImprovement(all, read<Laying | null>(next) ?? undefined, subject, raw)
    if (then.full !== undefined) expect(made).toBe(then.full)
    else expect(made).toEqual(read<Mask[]>(then.result).map(tidyMask))
    const after = read<Mask[]>(then.result ?? masks)
    expect(improvementChanges({ masks: all, raw }, { masks: after, raw }).changes).toEqual(then.told)
  })

  it.each(starts)('begin as strong as on the server: $name', ({ tones, starts: expected }) => {
    expect(values(startsOnSky(tones))).toEqual(expected)
  })

  it.each(subjectStarts)('begin as strong on somebody: $name', ({ tones, starts: expected }) => {
    expect(values(startsOnSubject(tones))).toEqual(expected)
  })

  it.each(skies)('see the same in a sky: $name', ({ tones, ...picture }) => {
    const found = skyTones(...pictureOf(picture))
    for (const [name, value] of Object.entries(tones))
      expect(found?.[name as keyof SkyTones], name).toBeCloseTo(value, 6)
  })

  it.each(subjects)('see the same of somebody: $name', ({ tones, ...picture }) => {
    const found = subjectTones(...pictureOf(picture))
    if (!tones) return expect(found).toBeUndefined()
    expect(found?.lightness).toBeCloseTo(tones.lightness, 6)
    expect(found?.around === null).toBe(tones.around === null)
    if (!tones.around) return
    expect(found?.around?.lightness).toBeCloseTo(tones.around.lightness, 6)
    expect(found?.around?.chroma).toBeCloseTo(tones.around.chroma, 6)
  })

  it('see none where nothing is clearly sky', () => {
    const picture = { data: new Uint8ClampedArray(16).fill(200), width: 2, height: 2 }
    expect(skyTones(picture, { width: 2, height: 2, cells: new Uint8Array(4).fill(100) })).toBeUndefined()
  })

  it.each<[Improved, MaskSubject['kind'], 1 | undefined]>([
    ['sky', 'sky', undefined],
    ['sky', 'sky', 1],
    ['subject', undefined, undefined],
    ['subject', 'person', 1],
    ['subject', 'everyone', undefined],
  ])('of the %s are told apart at every strength, for %s, from base %s', (improved, kind, raw) => {
    const subject: MaskSubject = { map: '5b'.repeat(32), ...(kind && { kind }) }
    for (const improvement of IMPROVEMENTS[improved]) {
      for (let strength = 1; strength <= 100; strength += 1) {
        const made = withImprovement([], { improvement, strength }, subject, raw)
        expect(typeof made === 'string' ? made : improvementIn(made, improved, raw)).toMatchObject({
          improvement,
          strength,
          subject,
        })
      }
    }
  })
})
