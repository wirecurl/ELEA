import { describe, expect, it } from 'vitest'

import { m } from '@/paraglide/messages'

import type { AssetEdit, PhotoEdit, PhotoVersion } from './api/schema.gen'
import { UNEDITED } from './photo-edit'
import {
  freeName,
  isSameVersion,
  MAX_VERSIONS,
  needsName,
  newVersionNameError,
  stateName,
  statesOf,
  suggestedName,
  VERSION_NAME_MAX,
  versionNameError,
  versionOf,
} from './versions'

const contrast = (value: number): PhotoEdit => ({ ...UNEDITED, adjustments: { contrast: value } })
const print: PhotoVersion = { name: 'Print', edit: contrast(20) }
const wall: PhotoVersion = { name: 'Wall', edit: { ...UNEDITED, quarterTurns: 1 } }
const shown = (settings = contrast(20)): AssetEdit => ({ settings, state: 'ready', rendering: null })
const told = (states: ReturnType<typeof statesOf>) =>
  states.map((state) => [stateName(state), state.isCurrent, state.isOriginal])

describe('the states of a photo', () => {
  it('are its versions as they came and last the original', () => {
    expect(told(statesOf({ edit: shown(), versions: [print, wall] }))).toEqual([
      ['Print', true, false],
      ['Wall', false, false],
      [m.history_original(), false, true],
    ])
  })

  it('begin with what it shows if that is no version', () => {
    expect(told(statesOf({ edit: shown(contrast(5)), versions: [print] }))).toEqual([
      [m.versions_now(), true, false],
      ['Print', false, false],
      [m.history_original(), false, true],
    ])
  })

  it('have the original as what is shown while there is no edit', () => {
    expect(told(statesOf({ edit: null, versions: [print] }))).toEqual([
      ['Print', false, false],
      [m.history_original(), true, true],
    ])
    expect(told(statesOf({ edit: null }))).toEqual([[m.history_original(), true, true]])
  })

  it('keep their keys when a name or what is shown changes', () => {
    const before = statesOf({ edit: shown(), versions: [print, wall] })
    const after = statesOf({ edit: shown(wall.edit), versions: [{ ...print, name: 'Oma' }, wall] })
    expect(after.map(({ key }) => key)).toEqual(before.map(({ key }) => key))
    expect(new Set(before.map(({ key }) => key)).size).toBe(3)
  })
})

describe('two states', () => {
  it('are the same however the settings are written', () => {
    const written = { ...contrast(20), perspective: {}, masks: [], retouch: [] }
    expect(isSameVersion({ edit: written }, print)).toBe(true)
    expect(versionOf([wall, print], { edit: written })).toBe(print)
    expect(isSameVersion({ edit: contrast(21) }, print)).toBe(false)
  })

  it('differ when their style does, except for the original', () => {
    const style = { look: { name: 'film' as const, strength: 100 } }
    expect(isSameVersion({ edit: UNEDITED, style: null }, { edit: UNEDITED })).toBe(true)
    const looks = { ...UNEDITED, adjustments: style }
    expect(isSameVersion({ edit: looks }, { edit: contrast(20) })).toBe(false)
  })
})

describe('the state before a new version', () => {
  it('needs a name unless it is the original, has one or stays', () => {
    const after = { edit: contrast(50) }
    expect(needsName({ edit: contrast(5) }, after, [print])).toBe(true)
    expect(needsName({ edit: UNEDITED }, after, [print])).toBe(false)
    expect(needsName({ edit: contrast(20) }, after, [print])).toBe(false)
    expect(needsName(after, after, [print])).toBe(false)
  })
})

describe('the name of a version', () => {
  it('is suggested with the first free number', () => {
    expect(freeName([])).toBe('Version 1')
    expect(freeName(['Version 1', 'Version 3'])).toBe('Version 2')
    expect(suggestedName(undefined, ['Version 1'])).toBe('Version 2')
  })

  it('has 1 to 80 characters, of which none controls anything', () => {
    expect(versionNameError('  ')).toBeDefined()
    expect(versionNameError('Print')).toBeUndefined()
    // One character each to the server, though two to JavaScript.
    expect(versionNameError('🌻'.repeat(VERSION_NAME_MAX))).toBeUndefined()
    expect(versionNameError('🌻'.repeat(VERSION_NAME_MAX + 1))).toBeDefined()
    expect(versionNameError('Pr\tint')).toBe(m.version_name_characters())
    expect(versionNameError(' Print\n')).toBeUndefined()
  })

  it('may be one that is taken when there are as many as can be, but no new one', () => {
    const taken = Array.from({ length: MAX_VERSIONS }, (_, index) => `Version ${index + 1}`)
    expect(newVersionNameError('Print', taken)).toBe(m.error_too_many_versions())
    expect(newVersionNameError(' Version 3 ', taken)).toBeUndefined()
    expect(newVersionNameError('Print', taken.slice(1))).toBeUndefined()
  })
})
