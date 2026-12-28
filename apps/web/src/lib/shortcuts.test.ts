import { afterEach, describe, expect, it } from 'vitest'

import { asksForShortcuts, isForText, isShortcut, ownsKeys, shortcutLabel } from '@/lib/shortcuts'
import { overwriteGetLocale } from '@/paraglide/runtime'

const press = (
  key: string,
  modifiers: Partial<Record<'shiftKey' | 'altKey' | 'ctrlKey' | 'metaKey', boolean>> = {},
) => ({
  key,
  shiftKey: false,
  altKey: false,
  ctrlKey: false,
  metaKey: false,
  ...modifiers,
})

afterEach(() => overwriteGetLocale(() => 'en'))

describe('shortcuts', () => {
  it('are pressed with their modifiers and no others, whatever caps lock does', () => {
    expect(isShortcut(press('r'), 'R')).toBe(true)
    expect(isShortcut(press('R'), 'R')).toBe(true)
    expect(isShortcut(press('R', { shiftKey: true }), 'R')).toBe(false)
    expect(isShortcut(press('R', { shiftKey: true }), 'Shift+R')).toBe(true)
    expect(isShortcut(press('r', { shiftKey: true }), 'Shift+R')).toBe(true)
    expect(isShortcut(press('r'), 'Shift+R')).toBe(false)
    expect(isShortcut(press('z', { ctrlKey: true }), 'Control+Z')).toBe(true)
    expect(isShortcut(press('z', { ctrlKey: true, shiftKey: true }), 'Control+Z')).toBe(false)
    expect(isShortcut(press('Delete'), 'Delete')).toBe(true)
    for (const modifier of ['altKey', 'ctrlKey', 'metaKey'] as const)
      expect(isShortcut(press('r', { [modifier]: true }), 'R')).toBe(false)
  })

  it('take a digit as the keyboard writes it, which may be with Shift', () => {
    expect(isShortcut(press('3'), '3')).toBe(true)
    expect(isShortcut(press('3', { shiftKey: true }), '3')).toBe(true)
    expect(isShortcut(press('#', { shiftKey: true }), '3')).toBe(false)
    expect(isShortcut(press('3', { ctrlKey: true }), '3')).toBe(false)
  })

  it('may have alternatives, and take the command key of a Mac for Control', () => {
    for (const event of [press('c'), press('c', { ctrlKey: true }), press('c', { metaKey: true })])
      expect(isShortcut(event, 'C Control+C')).toBe(true)
    expect(isShortcut(press('c', { shiftKey: true }), 'C Control+C')).toBe(false)
    expect(shortcutLabel('C Control+C')).toBe('C')
  })

  it('leave copying to the browser while text is selected', () => {
    document.body.innerHTML = '<p>Text</p>'
    getSelection()?.selectAllChildren(document.body)
    expect(isForText(press('c', { ctrlKey: true }))).toBe(true)
    expect(isForText(press('c'))).toBe(false)
    getSelection()?.removeAllRanges()
    expect(isForText(press('c', { ctrlKey: true }))).toBe(false)
  })

  it('are asked for with a question mark, which most keyboards type with Shift', () => {
    expect(asksForShortcuts(press('?', { shiftKey: true }))).toBe(true)
    expect(asksForShortcuts(press('?'))).toBe(true)
    expect(asksForShortcuts(press('?', { ctrlKey: true }))).toBe(false)
    expect(asksForShortcuts(press('/', { shiftKey: true }))).toBe(false)
  })

  it('are written as on the keyboard of the language', () => {
    expect(['Shift+R', 'Delete', 'ArrowLeft', '+', '-', '?', 'Control+Shift+Z'].map(shortcutLabel)).toEqual([
      'Shift+R',
      'Delete',
      '←',
      '+',
      '−',
      '?',
      'Ctrl+Shift+Z',
    ])
    overwriteGetLocale(() => 'de')
    expect(['Shift+R', 'Delete', 'Space', 'Control+K'].map(shortcutLabel)).toEqual([
      'Umschalt+R',
      'Entf',
      'Leertaste',
      'Strg+K',
    ])
  })

  it('leave the keys typed into a field or a dialog to it', () => {
    document.body.innerHTML =
      '<p id="page"></p><input id="field"><div role="dialog"><b id="dialog"></b></div><div contenteditable="true"><i id="text"></i></div>'
    const owned = (id: string) => ownsKeys(document.getElementById(id))
    expect(['page', 'field', 'dialog', 'text'].map(owned)).toEqual([false, true, true, true])
    expect(ownsKeys(null)).toBe(false)
  })
})
