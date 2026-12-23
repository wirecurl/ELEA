import { describe, expect, it } from 'vitest'

import type { EditStyle } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import {
  autoStyle,
  builtInStyles,
  findStyle,
  groupsOf,
  lookName,
  notesOf,
  presetsIn,
  styleName,
  styleOf,
} from './presets'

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

describe('the style a photo has', () => {
  const styles = [autoStyle(), ...builtInStyles(), styleOf(preset('a', 'Bought')), styleOf(preset('c', 'Other'))]
  const find = (style: Partial<EditStyle>) => findStyle(styles, { strength: 50, ...style })?.id

  it('is found by its key, its table or its settings', () => {
    expect(find({})).toBe('auto')
    expect(find({ adjustments: { look: { name: 'golden', strength: 100 } } })).toBe('look:golden')
    expect(find({ adjustments: { look: { name: 'Renamed', lut: 'a'.repeat(64), strength: 100 } } })).toBe('a')
    expect(find({ adjustments: { look: { name: 'golden', lut: 'b'.repeat(64), strength: 100 } } })).toBeUndefined()
    expect(find({ adjustments: { contrast: 5 }, name: 'Deleted' })).toBeUndefined()
  })

  it('is the one of its name when several set the same', () => {
    const [one, two] = [preset('a', 'One'), preset('b', 'Two')].map((made) =>
      styleOf({ ...made, adjustments: { contrast: 5 } }),
    )
    const of = (name: string) => findStyle([one, two], { adjustments: { contrast: 5 }, name, strength: 100 })?.id
    expect([of('One'), of('Two'), of('Renamed')]).toEqual(['a', 'b', 'a'])
  })

  it('has a name wherever it is from', () => {
    expect(styleName({ strength: 5 })).toBe(m.look_auto())
    expect(styleName({ strength: 5, adjustments: { look: { name: 'golden', strength: 100 } } })).toBe(m.look_golden())
    expect(styleName({ strength: 5, adjustments: { contrast: 5 }, name: 'Mine' })).toBe('Mine')
    expect(styleName({ strength: 5, adjustments: { contrast: 5 } })).toBe(m.edit_look_unnamed())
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
