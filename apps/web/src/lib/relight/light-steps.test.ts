import { describe, expect, it } from 'vitest'

import type { Adjustments } from '@/lib/api/schema.gen'
import { acting, slider } from '@/lib/base'
import { begin, changed, current, type Session, undone } from '@/lib/edit-steps'
import { draftOf, UNEDITED } from '@/lib/photo-edit'

import { onPicture, withLight, withoutLight } from './light-steps'

const SIZE = { width: 3000, height: 2000 }
const opened = (adjustments: Adjustments = {}, raw?: number) => begin(draftOf({ ...UNEDITED, adjustments, raw }, SIZE))
const set = (session: Session, adjustments: Adjustments, isRestored?: boolean) =>
  changed(session, { draft: { ...current(session).draft, adjustments }, isRestored }, 0)
const shown = (session: Session) => {
  const { raw, adjustments } = current(session).draft
  return { raw, ...adjustments }
}

describe('the light that comes to a session', () => {
  it('adds one step to what asks for it since it was opened', () => {
    const touched = set(set(opened(), { temperature: 60 }), { temperature: 60, contrast: 5 })
    const lit = withLight(touched)
    expect(lit.steps).toHaveLength(touched.steps.length + 1)
    expect(shown(lit)).toEqual({ raw: 1, temperature: slider(1, 60), contrast: 5 })
    expect(shown(undone(lit))).toEqual(shown(touched))
    expect(withLight(lit)).toBe(lit)
  })

  it('leaves alone what does not ask for it, and an edit from before', () => {
    for (const session of [
      opened(),
      set(opened(), { contrast: 5 }),
      opened({ temperature: 60 }),
      set(opened({ temperature: 60 }), { temperature: 70 }),
      opened({ temperature: 60 }, 1),
      set(opened(), { temperature: 60 }, true),
      set(set(opened(), { temperature: 60 }, true), { temperature: 70 }),
      undone(set(opened(), { temperature: 60 })),
    ]) {
      expect(withLight(session)).toBe(session)
    }
  })

  it('counts an edit from before as new once nothing asked for other light', () => {
    const session = set(set(opened({ temperature: 60 }), {}), { temperature: 20 })
    expect(shown(withLight(session))).toEqual({ raw: 1, temperature: 20 })
  })
})

describe('light that is refused', () => {
  it('has every step look the same with the picture', () => {
    const session = undone(set(opened({ temperature: 60 }, 1), { temperature: 80, tint: 5 }))
    const left = withoutLight(session)
    expect(left.steps.map(({ draft }) => [draft.raw, draft.adjustments])).toEqual([
      [undefined, { temperature: acting(1, 60) }],
      [undefined, { temperature: 100, tint: 5 }],
    ])
    expect([left.at, left.ahead]).toEqual([session.at, session.ahead])
    const plain = opened({ temperature: 60 })
    expect(withoutLight(plain)).toBe(plain)
  })

  it('does so with a saved state and its style', () => {
    const style = { strength: 100, own: {}, fitted: { temperature: 60 } }
    const { edit, style: left } = onPicture({ edit: { ...UNEDITED, raw: 1, adjustments: { temperature: 60 } }, style })
    expect(edit).toEqual({ ...UNEDITED, raw: undefined, adjustments: { temperature: acting(1, 60) } })
    expect(left?.fitted?.temperature).toBeCloseTo(acting(1, 60), 9)
  })
})
