import { describe, expect, it } from 'vitest'

import { type Controls, hidesWhenIdle, initialControls, nextControls } from './controls'

const pointer = initialControls(false)
const touch = initialControls(true)
const hidden: Controls = { shown: false, mode: 'pointer' }

describe('the viewer controls', () => {
  it('start shown, hiding when idle only with a pointer', () => {
    expect(pointer).toEqual({ shown: true, mode: 'pointer' })
    expect(hidesWhenIdle(pointer)).toBe(true)
    expect(touch).toEqual({ shown: true, mode: 'touch' })
    expect(hidesWhenIdle(touch)).toBe(false)
  })

  it('hide when the pointer rests, unless the user is at a control', () => {
    expect(nextControls(pointer, 'idle', false)).toEqual(hidden)
    expect(nextControls(pointer, 'idle', true)).toBe(pointer)
    expect(hidesWhenIdle(hidden)).toBe(false)
  })

  it('come back on movement, a key press or the focus', () => {
    expect(nextControls(hidden, 'move', false)).toEqual(pointer)
    expect(nextControls(hidden, 'key', false)).toEqual(pointer)
    expect(nextControls(hidden, 'focus', false)).toEqual(pointer)
  })

  it('stay the same object when nothing changes, so nothing renders again', () => {
    expect(nextControls(pointer, 'key', false)).toBe(pointer)
    expect(nextControls(pointer, 'move', false)).toBe(pointer)
    expect(nextControls(hidden, 'idle', false)).toBe(hidden)
  })

  it('toggle with a tap and then stay, whatever time passes', () => {
    const tapped = nextControls(pointer, 'tap', false)
    expect(tapped).toEqual({ shown: false, mode: 'touch' })
    expect(nextControls(tapped, 'tap', false)).toEqual(touch)
    expect(nextControls(touch, 'idle', false)).toBe(touch)
  })

  it('go back to hiding when idle once a pointer moves after a tap', () => {
    const moved = nextControls(nextControls(pointer, 'tap', false), 'move', false)
    expect(hidesWhenIdle(moved)).toBe(true)
  })
})
