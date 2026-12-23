import { describe, expect, it } from 'vitest'

import {
  begin,
  canRedo,
  changed,
  current,
  MAX_STEPS,
  redone,
  saved,
  settled,
  type Session,
  undone,
  wentTo,
} from './edit-steps'
import { draftOf, UNEDITED } from './photo-edit'

const SIZE = { width: 3000, height: 2000 }
const START = begin(draftOf(UNEDITED, SIZE))

/** A session after exposures set one after the other, each a second apart and settled. */
const exposed = (session: Session, ...values: number[]) =>
  values.reduce((before, exposure) => set(before, exposure, `exposure ${exposure}`, 0), session)

function set(session: Session, exposure: number, subject: string, now: number): Session {
  const { draft } = current(session)
  return changed(session, { draft: { ...draft, adjustments: { exposure } }, subject }, now)
}

const shown = (session: Session) => current(session).draft.adjustments.exposure
const told = (session: Session) => saved(session, SIZE).steps.map(({ edit }) => edit.adjustments?.exposure)

describe('steps', () => {
  it('make one of a drag, and of changes of the same thing shortly after each other', () => {
    let session = set(START, 1, 'exposure', 0)
    // However long the pointer rests on the way.
    session = settled(set(session, 2, 'exposure', 90_000), 90_000)
    session = settled(set(session, 3, 'exposure', 90_500), 90_500)
    expect(told(session)).toEqual([3])
    session = set(session, 4, 'exposure', 92_000)
    expect(told(session)).toEqual([3, 4])
    expect(shown(undone(undone(session)))).toBeUndefined()
  })

  it('stay apart when something else is changed in between or it was undone', () => {
    const session = set(set(set(START, 1, 'exposure', 0), 2, 'contrast', 1), 3, 'exposure', 2)
    expect(told(session)).toEqual([1, 2, 3])
    expect(told(set(undone(session), 4, 'contrast', 3))).toEqual([1, 2, 3, 2, 4])
  })

  it('are undone and redone one by one', () => {
    const session = exposed(START, 1, 2, 3)
    const back = undone(undone(session))
    expect([shown(back), shown(redone(back)), shown(redone(redone(back)))]).toEqual([1, 2, 3])
    expect(redone(redone(redone(back)))).toEqual(redone(redone(back)))
    expect(undone(undone(back))).toEqual(undone(back))
  })

  it('keep what was undone before another change', () => {
    const session = exposed(undone(undone(exposed(START, 1, 2, 3))), 4)
    expect(canRedo(session)).toBe(false)
    expect(told(session)).toEqual([1, 2, 3, 1, 4])
    // An undo leads back the way it came, not through what was left behind.
    expect(shown(undone(session))).toBe(1)
    expect(shown(undone(undone(session)))).toBeUndefined()
  })

  it('end with the one that was gone back to', () => {
    const session = exposed(START, 1, 2, 3)
    expect(told(wentTo(session, 1))).toEqual([1, 2, 3, 1])
    expect(saved(wentTo(session, 1), SIZE).edit.adjustments).toEqual({ exposure: 1 })
    expect(shown(undone(wentTo(session, 2)))).toBe(1)
  })
})

describe('saving', () => {
  it('names the presets and leaves out steps that changed nothing', () => {
    const preset = { id: 'p', name: 'Warm', settings: {}, strength: 100, over: {} }
    const { draft } = current(START)
    const session = changed(
      exposed(START, 1),
      { draft: { ...draft, adjustments: { exposure: 2 } }, applied: preset },
      0,
    )
    const same = changed(session, { draft: { ...draft, adjustments: { exposure: 2, tint: 0 } } }, 0)
    expect(saved(same, SIZE).steps.map(({ name }) => name)).toEqual([undefined, 'Warm'])
    expect(saved(session, SIZE).steps.map(({ name }) => name)).toEqual([undefined, 'Warm'])
  })

  it('thins many steps evenly and always keeps the last', () => {
    const values = Array.from({ length: 1000 }, (_, index) => (index + 1) / 1000)
    const steps = told(exposed(START, ...values))
    expect(steps).toHaveLength(MAX_STEPS)
    expect([steps[0], steps.at(-1)]).toEqual([0.001, 1])
    const gaps = steps.slice(1).map((value, index) => Math.round(1000 * ((value ?? 0) - (steps[index] ?? 0))))
    expect([Math.min(...gaps), Math.max(...gaps)]).toEqual([5, 6])
  })

  it('stays within what the server takes at once', () => {
    const points = Array.from({ length: 32 }, (_, x) => ({ x: 8 * x + 0.123456789, y: 7 * x + 0.123456789 }))
    const curves = { master: points, red: points, green: points, blue: points }
    let session = START
    for (let index = 0; index < 150; index += 1) {
      const { draft } = current(session)
      session = changed(session, { draft: { ...draft, adjustments: { curves, exposure: index / 100 } } }, 0)
    }
    const { edit, steps } = saved(session, SIZE)
    expect(JSON.stringify(steps).length).toBeLessThan(900_000)
    expect(steps.length).toBeGreaterThan(50)
    expect(steps.at(-1)?.edit).toEqual(edit)
  })
})
