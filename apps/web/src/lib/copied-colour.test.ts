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
  const settings: Adjustments = { exposure: 0.5, look: { name: 'A film', lut: '0'.repeat(64), strength: 80 } }

  it('outlast a reload, without what is neutral', async () => {
    copyColour({ ...settings, contrast: 0 })
    expect(await reloaded()).toEqual(settings)
    forgetCopiedColour()
    expect(localStorage.getItem(COPIED_COLOUR_KEY)).toBeNull()
    expect(await reloaded()).toBeUndefined()
  })

  it('follow the other tabs, also when the user signs out there', () => {
    const { result } = renderHook(useCopiedColour)
    inAnotherTab(JSON.stringify(settings))
    expect(result.current).toEqual(settings)
    inAnotherTab('"dark"', 'elea-theme')
    expect(result.current).toEqual(settings)
    inAnotherTab(null)
    expect(result.current).toBeUndefined()
    act(() => copyColour(settings))
    inAnotherTab(null, null)
    expect(result.current).toBeUndefined()
  })

  it('are nothing when what is stored is damaged', async () => {
    for (const stored of ['{', 'null', '[]', '{"exposure":9}', '{"curves":{"red":[{"x":0}]}}', '{"unknown":1}']) {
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
    expect(result.current).toEqual(settings)
  })
})
