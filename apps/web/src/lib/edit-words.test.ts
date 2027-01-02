import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import type { EditHistoryEntry, EditStyle, Mask, MaskPart, MaskSubject, PhotoEdit } from '@/lib/api/schema.gen'
import { overwriteGetLocale } from '@/paraglide/runtime'

import { resultOf, withOwnChange } from './edit-style'
import { changeWords, versionsOf } from './edit-words'
import { type Laying, withImprovement } from './improvements'
import {
  draftOf,
  type EditState,
  mirror,
  settingsOf,
  straightenTo,
  tiltTo,
  turn,
  UNEDITED,
  withRatio,
} from './photo-edit'

const SIZE = { width: 3000, height: 2000 }
const START = draftOf(UNEDITED, SIZE)
const words = (before: PhotoEdit, after: PhotoEdit, name?: string) =>
  changeWords({ edit: before }, { edit: after }, SIZE, name)
const adjusted = (adjustments: PhotoEdit['adjustments']): PhotoEdit => ({ ...UNEDITED, adjustments })

beforeEach(() => overwriteGetLocale(() => 'en'))
afterEach(() => overwriteGetLocale(() => 'en'))

describe('what an edit changed', () => {
  it('names amounts with their new value', () => {
    expect(words(UNEDITED, adjusted({ exposure: 0.4 }))).toBe('Exposure +0.4')
    expect(words(adjusted({ exposure: 0.4 }), adjusted({ exposure: 0.4, process: 2 }))).toBe('Exposure +0.4')
    expect(words(adjusted({ contrast: -20, tint: 3 }), adjusted({ tint: 3 }))).toBe('Contrast 0')
    const vignette = { amount: -30 }
    expect(words(UNEDITED, adjusted({ clarity: 20, vignette }))).toBe('Clarity +20, Vignette -30')
    expect(words(adjusted({ vignette }), adjusted({ vignette: { ...vignette, feather: 10 } }))).toBe('Vignette -30')
    const grain = { amount: 25 }
    expect(words(UNEDITED, adjusted({ grain }))).toBe('Grain +25')
    expect(words(adjusted({ grain }), adjusted({ grain: { ...grain, size: 10 } }))).toBe('Grain +25')
    expect(words(adjusted({ grain, tint: 3 }), adjusted({ tint: 3 }))).toBe('Grain 0')
    const sharpness = { amount: 40 }
    expect(words(UNEDITED, adjusted({ sharpness, noise: 30 }))).toBe('Denoise +30, Sharpness +40')
    expect(words(adjusted({ sharpness }), adjusted({ sharpness: { ...sharpness, radius: 2 } }))).toBe('Sharpness +40')
    overwriteGetLocale(() => 'de')
    expect(words(UNEDITED, adjusted({ exposure: -1.25 }))).toBe('Belichtung -1,25')
    expect(words(UNEDITED, adjusted({ dehaze: 40 }))).toBe('Dunst entfernen +40')
  })

  it('names an improvement of persons by whom it is for, beside that of the sky', () => {
    const [everyone, ann, sky] = (['everyone', 'person', 'sky'] as const).map((kind, index) => ({
      map: `${index}a`.repeat(32),
      kind,
    }))
    const laid = (...all: [Laying, MaskSubject][]): PhotoEdit =>
      all.reduce<PhotoEdit>((edit, [next, subject]) => {
        const masks = withImprovement(edit.masks ?? [], next, subject, undefined)
        return typeof masks === 'string' ? edit : { ...edit, masks }
      }, UNEDITED)
    const brighter: Laying = { improvement: 'brighter', strength: 45 }
    const bluer: Laying = { improvement: 'bluer', strength: 60 }
    expect(words(UNEDITED, laid([brighter, everyone]))).toBe('All people: Brighter, 45 %')
    expect(words(laid([brighter, everyone]), laid([brighter, ann]))).toBe('Person: Brighter, 45 %')
    expect(words(laid([bluer, sky], [brighter, ann]), laid([bluer, sky]))).toBe('Person: Brighter removed')
    expect(words(laid([bluer, sky]), laid([bluer, sky], [brighter, ann]))).toBe('Person: Brighter, 45 %')
    expect(words(laid([bluer, sky]), laid([brighter, ann]))).toBe('Sky: Bluer removed, Person: Brighter, 45 %')
  })

  it('names an improvement of the sky instead of all its masks do', () => {
    const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] }, adjustments: { contrast: 20 } }
    const improved = (next: Laying | undefined, masks: Mask[] = [line]): PhotoEdit => {
      const made = withImprovement(masks, next, { map: '5b'.repeat(32), kind: 'sky' }, undefined)
      return { ...UNEDITED, masks: typeof made === 'string' ? [] : made }
    }
    const [none, evening] = [improved(undefined), improved({ improvement: 'evening', strength: 60 })]
    expect(words(none, evening)).toBe('Sky: Evening light, 60 %')
    expect(words(evening, improved({ improvement: 'evening', strength: 35 }))).toBe('Sky: Evening light, 35 %')
    expect(words(evening, improved({ improvement: 'bluer', strength: 90 }))).toBe('Sky: Bluer, 90 %')
    expect(words(evening, none)).toBe('Sky: Evening light removed')
    // What is done by hand is told as what it is.
    const [first, ...others] = evening.masks ?? []
    const moved = { ...evening, masks: [{ ...first, adjustments: { contrast: 30 } }, ...others] }
    expect(words(evening, moved)).toBe('Gradient 1: Contrast +30')
    expect(words(evening, { ...evening, masks: [first, others[0]] })).toBe('Everything but the sky 1 removed')
  })

  it('does not tell of an improvement again when the light comes from somewhere else', () => {
    const laid = (raw: PhotoEdit['raw']): PhotoEdit => {
      const masks = withImprovement(
        [],
        { improvement: 'evening', strength: 60 },
        { map: '5b'.repeat(32), kind: 'sky' },
        raw,
      )
      return { ...UNEDITED, raw, masks: typeof masks === 'string' ? [] : masks }
    }
    expect(laid(1).masks).not.toEqual(laid(undefined).masks)
    expect(words(laid(undefined), laid(1))).toBe(words(UNEDITED, UNEDITED))
  })

  it('names looks, how strong they are, and that one is gone', () => {
    const golden = adjusted({ look: { name: 'golden', strength: 100 } })
    expect(words(UNEDITED, golden)).toBe('Look Golden light')
    expect(words(golden, adjusted({ look: { name: 'golden', strength: 59.6 } }))).toBe('Look Golden light, 60 %')
    expect(words(golden, adjusted({ exposure: 1 }))).toBe('Look removed, Exposure +1')
    expect(words(UNEDITED, adjusted({ look: { name: 'Bought', lut: 'a'.repeat(64), strength: 100 } }))).toBe(
      'Look Bought',
    )
  })

  it('names the style and how strong it is, and what was changed by hand under it', () => {
    const own = { contrast: 5 }
    const laid = (style: Partial<EditStyle>) => {
      const whole: EditStyle = { strength: 100, own, fitted: { ...own, exposure: 0.8 }, ...style }
      return { edit: adjusted(resultOf(whole)), style: whole }
    }
    const change = (before: EditState, after: EditState) => changeWords(before, after, SIZE)
    const plainly = { edit: adjusted(own) }
    const dusk = laid({ adjustments: { look: { name: 'dusk', strength: 100 } } })
    expect(change(plainly, laid({}))).toBe('Auto')
    expect(change(plainly, dusk)).toBe('Look Dusk')
    expect(change(dusk, laid({ ...dusk.style, strength: 59.6 }))).toBe('Look Dusk, 60 %')
    expect(change(dusk, laid({ ...dusk.style, exact: true }))).toBe('Look Dusk, not fitted')
    expect(change(dusk, laid({ name: 'Warm', adjustments: { tint: 5 }, strength: 40 }))).toBe('Preset “Warm”, 40 %')
    expect(change(dusk, plainly)).toBe('Look removed')
    const brighter = withOwnChange(dusk.style, dusk.edit.adjustments ?? {}, { ...dusk.edit.adjustments, exposure: 1 })
    expect(change(dusk, laid(brighter))).toBe('Exposure +1')
    expect(change(plainly, laid(brighter))).toBe('Look Dusk, Exposure +1')
    overwriteGetLocale(() => 'de')
    expect(change(plainly, laid({ strength: 30 }))).toBe('Automatik, 30 %')
  })

  it('counts what it does not name', () => {
    const many = adjusted({ exposure: 1, contrast: 5, tint: 5, grading: { balance: 5 }, ranges: { red: { hue: 5 } } })
    expect(words(UNEDITED, many)).toBe('Exposure +1, Contrast +5 and 3 more')
  })

  it('names a perspective as the photo shows it, without the crop it narrows', () => {
    const tilted = tiltTo(START, SIZE, 'vertical', 40)
    const both = tiltTo(tilted, SIZE, 'horizontal', -10)
    const saved = settingsOf(both, SIZE)
    expect(words(UNEDITED, settingsOf(tilted, SIZE))).toBe('Perspective: Vertical +40')
    expect(words(UNEDITED, saved)).toBe('Perspective: Vertical +40 / Horizontal -10')
    expect(words(saved, settingsOf(turn(both, 1), SIZE))).toBe('Turned')
    expect(words(saved, settingsOf(mirror(both), SIZE))).toBe('Mirrored')
    const turned = settingsOf(tiltTo(turn(START, 1), SIZE, 'vertical', 40), SIZE)
    expect(words(UNEDITED, turned)).toBe('Turned, Perspective: Vertical +40')
    const cropped = { left: 0.4, top: 0.4, width: 0.2, height: 0.2 }
    expect(words({ ...saved, crop: cropped }, { ...UNEDITED, crop: cropped, straighten: 1 })).toBe(
      'Straightened by 1°, Perspective removed',
    )
    overwriteGetLocale(() => 'de')
    expect(words(UNEDITED, settingsOf(tilted, SIZE))).toBe('Perspektive: Vertikal +40')
  })

  it('tells turning and mirroring from the crop that goes along', () => {
    const cropped = withRatio(START, SIZE, '4:3')
    const before = settingsOf(cropped, SIZE)
    expect(words(UNEDITED, before)).toBe('Cropped to 4:3')
    expect(words(before, settingsOf(turn(cropped, 1), SIZE))).toBe('Turned')
    expect(words(before, settingsOf(mirror(cropped), SIZE))).toBe('Mirrored')
    expect(words(before, settingsOf(mirror(turn(cropped, 3)), SIZE))).toBe('Mirrored, Turned')
    expect(words(UNEDITED, settingsOf(turn(cropped, 1), SIZE))).toBe('Turned, Cropped to 3:4')
  })

  it('tells straightening from the crop it narrows', () => {
    const tilted = straightenTo(START, SIZE, 2.5)
    const edit = settingsOf(tilted, SIZE)
    expect(words(UNEDITED, edit)).toBe('Straightened by 2.5°')
    expect(words(UNEDITED, settingsOf(withRatio(tilted, SIZE, 'square'), SIZE))).toBe(
      'Straightened by 2.5°, Cropped to 1:1',
    )
    expect(words({ ...edit, adjustments: { tint: 1 } }, adjusted({ tint: 1 }))).toBe('No longer straightened')
    const cropped = { ...edit, crop: { left: 0.4, top: 0.4, width: 0.2, height: 0.2 } }
    expect(words({ ...cropped, adjustments: { tint: 1 } }, adjusted({ tint: 1 }))).toBe(
      'No longer straightened, Crop removed',
    )
  })

  it('says that a crop of no known ratio, or none, is left', () => {
    const cropped = { ...UNEDITED, crop: { left: 0.1, top: 0.1, width: 0.5, height: 0.2 } }
    expect(words(UNEDITED, cropped)).toBe('Cropped')
    expect(words({ ...cropped, adjustments: { tint: 1 } }, adjusted({ tint: 1 }))).toBe('Crop removed')
  })

  it('names the preset instead of its settings, but not instead of the crop', () => {
    const edit = settingsOf({ ...withRatio(START, SIZE, 'square'), adjustments: { exposure: 1, tint: 4 } }, SIZE)
    expect(words(UNEDITED, edit, 'Portrait')).toBe('Preset “Portrait”, Cropped to 1:1')
  })

  it('counts the spots that came or went', () => {
    const retouched = (count: number, x = 0.1): PhotoEdit => ({
      ...UNEDITED,
      retouch: Array.from({ length: count }, () => ({
        radius: 0.01,
        pieces: [{ points: [[0.4, 0.3]], from: [x, 0] }],
      })),
    })
    expect(words(UNEDITED, retouched(1))).toBe('Spot retouched')
    expect(words(retouched(1), retouched(4))).toBe('3 spots retouched')
    expect(words(retouched(2), retouched(1))).toBe('Retouched spot removed')
    expect(words(retouched(4), retouched(1))).toBe('3 retouched spots removed')
    expect(words(retouched(2), retouched(2, 0.2))).toBe('Retouched spot changed')
  })

  it('counts the red eyes that came or went', () => {
    const corrected = (count: number, x = 0.4): PhotoEdit => ({
      ...UNEDITED,
      eyes: Array.from({ length: count }, () => ({ at: [x, 0.3], radius: 0.01, least: 2 })),
    })
    expect(words(UNEDITED, corrected(1))).toBe('Red eye corrected')
    expect(words(corrected(1), corrected(3))).toBe('2 red eyes corrected')
    expect(words(corrected(2), corrected(1))).toBe('Correction of a red eye removed')
    expect(words(corrected(4), corrected(2))).toBe('Correction of 2 red eyes removed')
    expect(words(corrected(2), corrected(2, 0.5))).toBe('Correction of a red eye changed')
  })

  it('names masks by their kind and number, and what changed about one', () => {
    const [line, round]: Mask[] = [
      { gradient: { from: [0, 0], to: [0, 1] } },
      { circle: { centre: [0.5, 0.5], radii: [0.1, 0.1], feather: 50 } },
    ]
    const masked = (...masks: Mask[]): PhotoEdit => ({ ...UNEDITED, masks })
    expect(words(UNEDITED, masked(line))).toBe('Gradient 1 added')
    expect(words(masked(line, round), masked(line, round, line))).toBe('Gradient 2 added')
    expect(words(masked(line, round, line), masked(round, line))).toBe('Gradient 1 removed')
    expect(words(masked(line, round), masked(line))).toBe('Circle 1 removed')
    const strong = { ...round, adjustments: { exposure: 1, clarity: -20 } }
    expect(words(masked(line, round), masked(line, strong))).toBe('Circle 1: Exposure +1, Circle 1: Clarity -20')
    expect(words(masked(strong), masked({ ...strong, adjustments: { exposure: 1 } }))).toBe('Circle 1: Clarity 0')
    expect(words(masked(line), masked({ ...line, inverted: true }))).toBe('Gradient 1 changed')
    const { circle } = round
    const joined = (...parts: MaskPart[]) => masked({ ...line, parts })
    expect(words(masked(line), joined({ circle }))).toBe('Gradient 1: Circle added')
    expect(words(masked(line), joined({ circle, subtracts: true }))).toBe('Gradient 1: Circle subtracted')
    const within = { circle, subtracts: true, inverted: true }
    expect(words(joined({ circle }), joined({ circle }, within))).toBe('Gradient 1: only within (Circle)')
    expect(words(joined({ circle }, within, { circle }), joined({ circle }, { circle }))).toBe(
      'Gradient 1: Circle removed',
    )
    expect(words(joined({ circle }, within), joined({ circle }))).toBe('Gradient 1: Circle removed')
    expect(words(joined({ circle }), joined({ circle, subtracts: true }))).toBe('Gradient 1 changed')
    const subject = { map: 'ab'.repeat(32) }
    const background = { subject, inverted: true }
    expect(words(UNEDITED, masked({ subject }))).toBe('Subject 1 added')
    expect(words(masked({ subject }), masked({ subject }, background))).toBe('Background 1 added')
    expect(words(masked(line), joined({ subject, subtracts: true }))).toBe('Gradient 1: Subject subtracted')
    expect(words(masked(line), joined(background))).toBe('Gradient 1: Background added')
    const sky = { subject: { ...subject, kind: 'sky' as const } }
    expect(words(masked({ subject }), masked({ subject }, sky))).toBe('Sky 1 added')
    expect(words(masked(sky), masked(sky, { ...sky, inverted: true }))).toBe('Everything but the sky 1 added')
    const all = { subject: { ...subject, kind: 'everyone' as const } }
    expect(words(masked({ subject }), masked({ subject }, all))).toBe('All people 1 added')
    // Going back to the photo as it was is said as such.
    expect(words(masked(line), UNEDITED)).toBe('Reset')
    overwriteGetLocale(() => 'de')
    expect(words(UNEDITED, masked(line))).toBe('Linearer Verlauf 1 hinzugefügt')
    expect(words(UNEDITED, masked({ strokes: [{ radius: 0.1, softness: 0, points: [[0, 0]] }] }))).toBe(
      'Pinsel 1 hinzugefügt',
    )
  })

  it('names what looks different with the light of the sensor, whatever its number', () => {
    const settings = { temperature: 20, exposure: -1, contrast: 5 }
    const mask: Mask = { gradient: { from: [0, 0], to: [0, 1] }, adjustments: { tint: 10, contrast: 5 } }
    expect(words(adjusted(settings), { ...adjusted(settings), raw: 1 })).toBe('Exposure -1, Temperature +20')
    expect(words({ ...UNEDITED, raw: 1, masks: [mask] }, { ...UNEDITED, masks: [mask] })).toBe('Gradient 1: Tint +10')
    expect(words({ ...adjusted(settings), raw: 1 }, { ...adjusted(settings), raw: 1 })).toBe('No change')
  })

  it('has words for everything set back, and for nothing', () => {
    expect(words(adjusted({ exposure: 1 }), UNEDITED)).toBe('Reset')
    expect(words(UNEDITED, UNEDITED)).toBe('No change')
  })
})

describe('the saved versions', () => {
  const entry = (id: number, edit: PhotoEdit | null, extra: Partial<EditHistoryEntry> = {}): EditHistoryEntry => ({
    id,
    action: 'edited',
    author: { id: 'u', name: 'Anna' },
    createdAt: `2026-12-0${id}T10:00:00Z`,
    edit,
    steps: [],
    undone: false,
    ...extra,
  })
  const first = adjusted({ exposure: 1, contrast: 10 })

  it('follow from one another', () => {
    const versions = versionsOf(
      [
        entry(1, first, { steps: [{ edit: adjusted({ exposure: 1 }) }, { edit: first }] }),
        entry(2, adjusted({ contrast: 10 }), { steps: [{ edit: adjusted({ contrast: 10 }) }] }),
        entry(3, first, { action: 'undone' }),
        entry(4, null, { action: 'reset' }),
        entry(5, first),
        entry(6, adjusted({ tint: 5 }), { action: 'styled', name: 'Cold' }),
        entry(7, first, { action: 'copied' }),
        entry(8, adjusted({ tint: 5 }), { action: 'takenOver' }),
      ],
      SIZE,
    )
    expect(versions.map(({ title }) => title)).toEqual([
      'Exposure +1, Contrast +10',
      'Exposure 0',
      'Undone',
      'Reset',
      expect.stringMatching(/^Back to the version of Dec 3, 2026/),
      'Preset “Cold”',
      'Light and colour of another photo',
      'Taken over from a merged duplicate',
    ])
    // A single step says nothing its version does not.
    expect(versions.map(({ steps }) => steps.map(({ title }) => title))).toEqual([
      ['Exposure +1', 'Contrast +10'],
      ...Array.from({ length: 7 }, () => []),
    ])
    expect(versions[3].edit).toEqual(UNEDITED)
  })

  it('say of what style copied light and colour are', () => {
    const style = { adjustments: { look: { name: 'mist', strength: 100 } }, strength: 60, fitted: { contrast: 10 } }
    const [version] = versionsOf([entry(1, adjusted({ contrast: 6 }), { action: 'copied', style })], SIZE)
    expect(version.title).toBe('Look Mist, 60 %, from another photo')
    expect(version.style).toEqual(style)
  })
})
