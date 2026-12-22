import { describe, expect, it } from 'vitest'

import { aspectCode, aspectOf } from './aspects'

describe('aspectCode', () => {
  it('gives an aspect ratio the character nearest it, as the server does', () => {
    expect([1, 1.5, 4 / 3, 16 / 9, 2 / 3, 0.75, 9 / 16, 2.5].map(aspectCode).join('')).toBe('gpntXZT1')
    // A month of 3:2, 3:5, square, 5:4 and an unknown size, as the server's tests have it.
    expect([1500 / 1000, 600 / 1000, 1, 1250 / 1000, 1].map(aspectCode).join('')).toBe('pUglg')
  })

  it('draws the boundaries between characters where the server does, to the bit', () => {
    expect(aspectCode(0.25547428716352916)).toBe('B')
    expect(aspectCode(0.2554742871635291)).toBe('A')
    expect(aspectCode(1.021897148654114)).toBe('h')
    expect(aspectCode(1.0218971486541137)).toBe('g')
    expect(aspectCode(3.74833526822058)).toBe('_')
    expect(aspectCode(3.7483352682205795)).toBe('-')
  })

  it('gives ratios beyond the range the first or last character', () => {
    expect([0, 0.01, 0.25, Number.NaN].map(aspectCode).join('')).toBe('AAAA')
    expect([4, 100, Number.POSITIVE_INFINITY].map(aspectCode).join('')).toBe('___')
  })
})

describe('aspectOf', () => {
  it('reads the ratio a character stands for', () => {
    expect(aspectOf('g')).toBe(1)
    expect(aspectOf('A')).toBe(0.25)
    expect(aspectOf('w')).toBe(2)
    expect(aspectOf('_')).toBeCloseTo(2 ** (31 / 16))
  })

  it('takes what it does not know for a square', () => {
    expect([aspectOf('*'), aspectOf(''), aspectOf('gg')]).toEqual([1, 1, 1])
  })

  it('keeps a ratio within half a step of the original', () => {
    for (let ratio = 0.26; ratio < 3.8; ratio *= 1.01) {
      const back = aspectOf(aspectCode(ratio))
      expect(Math.abs(Math.log2(back / ratio))).toBeLessThanOrEqual(1 / 32 + 1e-12)
    }
  })
})
