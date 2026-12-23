import { afterEach, describe, expect, it } from 'vitest'

import { focusTile } from './focus-tile'

const page = (hidden: boolean) => {
  document.body.innerHTML = `<div${hidden ? ' aria-hidden="true"' : ''}><a href="/photos/a">a</a></div><button></button>`
  const [tile, button] = [document.querySelector('a'), document.querySelector('button')]
  if (!tile || !button) throw new Error('no page')
  button.focus()
  return { tile, button }
}

afterEach(() => {
  document.body.innerHTML = ''
})

describe('focusing a tile', () => {
  it('takes the focus on the page', () => {
    const { tile } = page(false)
    focusTile(tile)
    expect(document.activeElement).toBe(tile)
  })

  it('leaves the focus in what is open over the page', () => {
    const { tile, button } = page(true)
    focusTile(tile)
    expect(document.activeElement).toBe(button)
  })
})
