import { act, render } from '@testing-library/react'
import { StrictMode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { Thumbnail } from './thumbnail'

afterEach(() => vi.restoreAllMocks())

const images = () => [...document.querySelectorAll('img')]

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
})
