import { describe, expect, it } from 'vitest'

import { isTap, TAP_MS, TAP_SLOP } from './gestures'

const at = (x: number, y: number, time = 0) => ({ x, y, time })

describe('a tap', () => {
  it('is a short touch that stays in place', () => {
    expect(isTap(at(100, 100), at(103, 104, 120))).toBe(true)
  })

  it('is no tap once it moved as far as the slop', () => {
    expect(isTap(at(100, 100), at(100 + TAP_SLOP, 100, 50))).toBe(false)
  })

  it('is no tap when held too long', () => {
    expect(isTap(at(100, 100), at(100, 100, TAP_MS))).toBe(false)
  })
})
