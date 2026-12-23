import { act, fireEvent, render } from '@testing-library/react'
import { StrictMode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { Thumbnail } from './thumbnail'

afterEach(() => vi.restoreAllMocks())

const images = () => [...document.querySelectorAll('img')]
const sources = () => images().map((image) => image.getAttribute('src'))

describe('a thumbnail', () => {
  it('drops its request once it is gone, but not when React only checks its refs', async () => {
    vi.spyOn(HTMLImageElement.prototype, 'complete', 'get').mockReturnValue(false)
    const { unmount } = render(<Thumbnail id="a" version="1" />, { wrapper: StrictMode })
    const [image] = images()
    await act(async () => undefined)
    expect(image?.getAttribute('src')).toBe('/api/assets/a/thumbnail?v=1')

    unmount()
    await act(async () => undefined)
    expect(image?.hasAttribute('src')).toBe(false)
  })

  it('keeps the picture before under the new one until that is decoded', async () => {
    let decoded: () => void = () => undefined
    vi.spyOn(HTMLImageElement.prototype, 'decode').mockReturnValue(new Promise((resolve) => (decoded = resolve)))
    const { rerender } = render(<Thumbnail id="a" version="1" />)
    const [first] = images()

    rerender(<Thumbnail id="a" version="2" />)
    // Another one yet, before the second has shown.
    rerender(<Thumbnail id="a" version="3" />)
    expect(sources()).toEqual(['/api/assets/a/thumbnail?v=1', '/api/assets/a/thumbnail?v=3'])
    const [before, next] = images()
    if (!next) throw new Error('no new picture')
    fireEvent.load(next)
    await act(async () => undefined)
    expect(images()).toEqual([before, next])

    await act(async () => decoded())
    expect(images()).toEqual([next])
    expect(first?.isConnected).toBe(false)
  })

  it('shows nothing of another photo in the same place', () => {
    const { rerender } = render(<Thumbnail id="a" version="1" />)
    rerender(<Thumbnail id="b" version="1" />)
    expect(sources()).toEqual(['/api/assets/b/thumbnail?v=1'])
  })
})
