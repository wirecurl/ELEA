import { afterEach, describe, expect, it } from 'vitest'

import { durationToken, easingToken, parseDuration } from './tokens'

describe('a duration token', () => {
  it('is read in milliseconds or seconds, as minified CSS writes it', () => {
    expect(parseDuration('360ms')).toBe(360)
    expect(parseDuration(' .36s ')).toBeCloseTo(360)
    expect(parseDuration('1.5s')).toBe(1500)
  })

  it('is none when it is no duration', () => {
    expect(parseDuration('')).toBe(0)
    expect(parseDuration('fast')).toBe(0)
    expect(parseDuration('360')).toBe(0)
    expect(parseDuration('-1s')).toBe(0)
  })
})

describe('the tokens of the document', () => {
  afterEach(() => document.documentElement.removeAttribute('style'))

  it('are read from its root', () => {
    document.documentElement.style.setProperty('--duration-test', '.2s')
    document.documentElement.style.setProperty('--ease-test', 'cubic-bezier(0.2, 0, 0, 1)')
    expect(durationToken('--duration-test')).toBeCloseTo(200)
    expect(easingToken('--ease-test')).toBe('cubic-bezier(0.2, 0, 0, 1)')
  })

  it('fall back to no duration and a plain easing where missing', () => {
    expect(durationToken('--duration-missing')).toBe(0)
    expect(easingToken('--ease-missing')).toBe('ease-out')
  })
})
