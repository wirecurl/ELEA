import { describe, expect, it } from 'vitest'

import { jumpAt, nextSpeed } from './player'

describe('nextSpeed', () => {
  it('goes step by step and stays at the ends', () => {
    expect(nextSpeed(1, 'faster')).toBe(1.25)
    expect(nextSpeed(1, 'slower')).toBe(0.75)
    expect(nextSpeed(2, 'faster')).toBe(2)
    expect(nextSpeed(0.5, 'slower')).toBe(0.5)
  })

  it('finds the way back from a speed of the browser', () => {
    expect(nextSpeed(0.25, 'faster')).toBe(0.5)
    expect(nextSpeed(0.25, 'slower')).toBe(0.25)
    expect(nextSpeed(1.75, 'slower')).toBe(1.5)
  })
})

describe('jumpAt', () => {
  it('goes back at the left, forward at the right and nowhere in the middle', () => {
    const rect = { left: 100, width: 300 }
    expect(jumpAt(110, rect)).toBe('back')
    expect(jumpAt(250, rect)).toBeUndefined()
    expect(jumpAt(390, rect)).toBe('forward')
  })
})
