import { act, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Adjustments } from '@/lib/api/schema.gen'

import { COPIED_COLOUR_KEY, copyColour, forgetCopiedColour, useCopiedColour } from './copied-colour'

beforeEach(forgetCopiedColour)
afterEach(() => vi.restoreAllMocks())

/** What a page that is opened now finds. */
async function reloaded() {
  vi.resetModules()
  const fresh = await import('./copied-colour')
  return renderHook(() => fresh.useCopiedColour()).result.current
}
const inAnotherTab = (newValue: string | null, key: string | null = COPIED_COLOUR_KEY) =>
  act(() => window.dispatchEvent(new StorageEvent('storage', { key, newValue })))

describe('the copied light and colour', () => {
  const settings: Adjustments = { exposure: 0.5, tint: 5 }
  const colour = { adjustments: settings }

  it('outlast a reload, without what is neutral', async () => {
    copyColour({ ...settings, contrast: 0 })
    expect(await reloaded()).toEqual(colour)
    forgetCopiedColour()
    expect(localStorage.getItem(COPIED_COLOUR_KEY)).toBeNull()
    expect(await reloaded()).toBeUndefined()
  })

  it('keep the style in them, or their look as one', async () => {
    const style = { strength: 50, own: { tint: 5 }, fitted: { exposure: 1, tint: 5 } }
    copyColour(settings, style)
    expect(await reloaded()).toEqual({ ...colour, style })
    copyColour({ look: { name: 'mist', strength: 40 } })
    expect((await reloaded())?.style).toMatchObject({ exact: true, strength: 40 })
  })

  it('keep whether they are for the light of a RAW', async () => {
    copyColour({ temperature: 60 }, undefined, 1)
    expect(await reloaded()).toEqual({ adjustments: { temperature: 60 }, raw: 1 })
    copyColour({ temperature: 60 }, undefined, 0)
    expect(await reloaded()).toEqual({ adjustments: { temperature: 60 } })
  })

  it('follow the other tabs, also when the user signs out there', () => {
    const { result } = renderHook(useCopiedColour)
    inAnotherTab(JSON.stringify(colour))
    expect(result.current).toEqual(colour)
    inAnotherTab('"dark"', 'elea-theme')
    expect(result.current).toEqual(colour)
    inAnotherTab(null)
    expect(result.current).toBeUndefined()
    act(() => copyColour(settings))
    inAnotherTab(null, null)
    expect(result.current).toBeUndefined()
  })

  it('are nothing when what is stored is damaged', async () => {
    for (const stored of [
      '{',
      'null',
      '[]',
      '{"exposure":1}',
      '{"adjustments":{"exposure":9}}',
      '{"adjustments":{"unknown":1}}',
      '{"adjustments":{},"style":{"strength":"all"}}',
      '{"adjustments":{},"raw":2}',
    ]) {
      localStorage.setItem(COPIED_COLOUR_KEY, stored)
      expect(await reloaded()).toBeUndefined()
    }
  })

  it('last until the page is left where nothing can be stored', () => {
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new DOMException('full', 'QuotaExceededError')
    })
    const { result } = renderHook(useCopiedColour)
    act(() => copyColour(settings))
    expect(result.current).toEqual(colour)
  })
})
