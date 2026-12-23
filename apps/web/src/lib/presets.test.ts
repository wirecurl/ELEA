import { describe, expect, it } from 'vitest'

import { m } from '@/paraglide/messages'

import { appliedTo, builtInStyles, groupsOf, lookName, notesOf, presetsIn, styleOf, withStyle } from './presets'

const preset = (id: string, name: string, group?: string) => ({
  id,
  name,
  group,
  adjustments: { look: { name, lut: id.repeat(64), strength: 100 } },
  notes: [],
  createdAt: '2026-12-01T10:00:00Z',
})

describe('names of looks', () => {
  it('translates built-in looks only', () => {
    expect(lookName({ name: 'golden' })).toBe(m.look_golden())
    expect(lookName({ name: 'golden', lut: 'a'.repeat(64) })).toBe('golden')
    // A look of a newer server, and a name every object has.
    expect(lookName({ name: 'aurora' })).toBe('aurora')
    expect(lookName({ name: 'constructor' })).toBe('constructor')
  })
})

describe('groups', () => {
  it('are sorted by name, as are the presets in them', () => {
    const presets = [preset('a', 'Tone 10', 'b'), preset('b', 'Tone 9', 'b'), preset('c', 'X', 'A'), preset('d', 'Y')]
    expect(groupsOf(presets)).toEqual(['A', 'b'])
    expect(presetsIn(presets, 'b').map(({ name }) => name)).toEqual(['Tone 9', 'Tone 10'])
    expect(presetsIn(presets, undefined).map(({ name }) => name)).toEqual(['Y'])
  })
})

describe('the look a photo has', () => {
  const styles = [...builtInStyles(), styleOf(preset('a', 'Bought'))]

  it('is found by its key or its table, and can be made weaker', () => {
    const adjustments = { exposure: 1, look: { name: 'Renamed', lut: 'a'.repeat(64), strength: 60 } }
    const applied = appliedTo(adjustments, undefined, styles)
    expect(applied).toMatchObject({ id: 'a', strength: 60, over: { exposure: 1 } })
    if (applied) expect(withStyle(applied)).toEqual(adjustments)
    expect(appliedTo({ look: { name: 'golden', strength: 5 } }, undefined, styles)?.id).toBe('look:golden')
  })

  it('keeps its strength when it is none of those offered', () => {
    const adjustments = { look: { name: 'golden', lut: 'b'.repeat(64), strength: 60 } }
    const applied = appliedTo(adjustments, undefined, styles)
    expect(applied?.id).toBeUndefined()
    if (applied) expect(withStyle({ ...applied, strength: 30 }).look?.strength).toBe(30)
  })

  it('is nothing for a photo without one', () => {
    expect(appliedTo({ exposure: 1 }, undefined, styles)).toBeUndefined()
  })
})

describe('notes', () => {
  it('tell what is left out from what is only close', () => {
    expect(notesOf([])).toEqual([])
    expect(notesOf([{ kind: 'profile', detail: null }, { kind: 'parametricCurve' }])).toEqual([
      m.preset_left_out({ notes: m.preset_note_profile_unnamed() }),
      m.preset_close({ notes: m.preset_note_parametric_curve() }),
    ])
  })
})
