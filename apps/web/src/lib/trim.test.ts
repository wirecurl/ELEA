import { describe, expect, it } from 'vitest'

import type { AssetTrim } from '@/lib/api/schema.gen'

import { delayOf, endingAt, isWhole, playedOf, startingAt, wholeOf } from './trim'

const trim = (extra: Partial<AssetTrim> = {}): AssetTrim => ({
  startMs: 2_000,
  endMs: 6_000,
  state: 'ready',
  renderingId: 'part',
  downloadDelayMs: null,
  ...extra,
})

describe('the part of a video', () => {
  const part = { startMs: 2_000, endMs: 6_000 }

  it('keeps a second between its ends, inside of the video', () => {
    expect(startingAt(part, 3_000, 10_000)).toEqual({ startMs: 3_000, endMs: 6_000 })
    expect(startingAt(part, 5_900, 10_000)).toEqual({ startMs: 5_000, endMs: 6_000 })
    expect(startingAt(part, -5, 10_000)).toEqual({ startMs: 0, endMs: 6_000 })
    expect(endingAt(part, 2_100, 10_000)).toEqual({ startMs: 2_000, endMs: 3_000 })
    expect(endingAt(part, 12_000, 10_000)).toEqual({ startMs: 2_000, endMs: 10_000 })
  })

  it('takes whole milliseconds, as the server does', () => {
    expect(startingAt(part, 2_345.678, 10_000).startMs).toBe(2_346)
  })

  it('is all of a video that is shorter than a second', () => {
    const whole = wholeOf(700)
    expect(startingAt(whole, 300, 700)).toEqual(whole)
    expect(endingAt(whole, 300, 700)).toEqual(whole)
    expect(isWhole(whole, 700)).toBe(true)
    expect(isWhole({ startMs: 0, endMs: 699 }, 700)).toBe(false)
  })
})

describe('what plays of a video', () => {
  it('is what shows, under an address of its own for every picture', () => {
    expect(playedOf(null, 'hash')).toEqual({ extent: { version: 'hash' }, offsetMs: 0 })
  })

  it('is the part alone once it is made, and before that of the whole', () => {
    expect(playedOf(trim(), 'hash')).toEqual({ extent: { trim: 'part' }, offsetMs: 2_000 })
    for (const state of ['pending', 'failed'] as const) {
      expect(playedOf(trim({ state, renderingId: null }), 'hash')).toEqual({
        extent: { whole: true },
        offsetMs: 0,
        part: { startMs: 2_000, endMs: 6_000 },
      })
    }
  })
})

it('tells a later begin of the download only when it shows', () => {
  expect(delayOf(null)).toBeUndefined()
  expect(delayOf(trim())).toBeUndefined()
  expect(delayOf(trim({ downloadDelayMs: 99 }))).toBeUndefined()
  expect(delayOf(trim({ downloadDelayMs: 100 }))).toBe(100)
})
