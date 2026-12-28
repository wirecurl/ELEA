import { describe, expect, it } from 'vitest'

import { actionOf, stepCompared } from './keys'

const press = (key: string, modifiers: Partial<{ altKey: boolean; ctrlKey: boolean; metaKey: boolean }> = {}) => ({
  key,
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  ...modifiers,
})

describe('actionOf', () => {
  it('reads the keys of the comparison', () => {
    expect(actionOf(press('ArrowLeft'))).toEqual({ type: 'previousGroup' })
    expect(actionOf(press('ArrowRight'))).toEqual({ type: 'nextGroup' })
    expect(actionOf(press('ArrowUp'))).toEqual({ type: 'previousCompared' })
    expect(actionOf(press('ArrowDown'))).toEqual({ type: 'nextCompared' })
    expect(actionOf(press(' '))).toEqual({ type: 'flip' })
    expect(actionOf(press('0'))).toEqual({ type: 'zoomReset' })
    expect(actionOf(press('-'))).toEqual({ type: 'zoomOut' })
    expect(actionOf(press('?'))).toEqual({ type: 'help' })
  })

  it('takes letters in either case and plus with or without Shift', () => {
    for (const key of ['f', 'F']) expect(actionOf(press(key))).toEqual({ type: 'toggleMode' })
    for (const key of ['m', 'M']) expect(actionOf(press(key))).toEqual({ type: 'merge' })
    for (const key of ['d', 'D']) expect(actionOf(press(key))).toEqual({ type: 'dismiss' })
    for (const key of ['z', 'Z']) expect(actionOf(press(key))).toEqual({ type: 'zoomToggle' })
    for (const key of ['i', 'I']) expect(actionOf(press(key))).toEqual({ type: 'toggleFacts' })
    for (const key of ['+', '=']) expect(actionOf(press(key))).toEqual({ type: 'zoomIn' })
  })

  it('keeps the asset of a digit from 1 to 9, counted from 0', () => {
    expect(actionOf(press('1'))).toEqual({ type: 'keep', index: 0 })
    expect(actionOf(press('9'))).toEqual({ type: 'keep', index: 8 })
  })

  it('leaves other keys and every key with Ctrl, Alt or Cmd to the browser', () => {
    for (const key of ['x', 'Enter', 'Escape', 'Tab', '10', 'F5']) expect(actionOf(press(key))).toBeUndefined()
    expect(actionOf(press('+', { ctrlKey: true }))).toBeUndefined()
    expect(actionOf(press('0', { metaKey: true }))).toBeUndefined()
    expect(actionOf(press('ArrowRight', { altKey: true }))).toBeUndefined()
  })
})

describe('stepCompared', () => {
  const ids = ['a', 'b', 'c', 'd']

  it('steps through the others and around, skipping the one kept', () => {
    expect(stepCompared(ids, 'a', 'b', 1)).toBe('c')
    expect(stepCompared(ids, 'a', 'd', 1)).toBe('b')
    expect(stepCompared(ids, 'a', 'b', -1)).toBe('d')
    expect(stepCompared(ids, 'c', 'b', 1)).toBe('d')
  })

  it('starts at the first or last other when the compared one is not among them', () => {
    expect(stepCompared(ids, 'a', 'a', 1)).toBe('b')
    expect(stepCompared(ids, 'a', 'gone', -1)).toBe('d')
  })

  it('stays with the only other and with a group of one', () => {
    expect(stepCompared(['a', 'b'], 'a', 'b', 1)).toBe('b')
    expect(stepCompared(['a'], 'a', 'a', -1)).toBe('a')
  })
})
