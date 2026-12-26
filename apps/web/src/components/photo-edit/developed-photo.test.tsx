import { render, waitFor } from '@testing-library/react'
import { expect, test, vi } from 'vitest'

import type { Lut } from '@/lib/color/lut'
import { painterFor } from '@/lib/color/painter'

import { DevelopedPhoto } from './developed-photo'

vi.mock('@/lib/color/painter')

const lut: Lut = { size: 2, values: new Float32Array(24), shaper: new Float32Array(2) }

test('goes on without the graphics card once that fails', async () => {
  const made = { hard: document.createElement('canvas'), soft: document.createElement('canvas') }
  const drawn = vi.fn(() => true)
  const dispose = vi.fn()
  vi.mocked(painterFor).mockImplementation((_, soft) =>
    soft
      ? { canvas: made.soft, take: () => {}, draw: drawn, dispose: () => {} }
      : { canvas: made.hard, take: () => {}, draw: () => false, dispose },
  )
  const onDrawn = vi.fn()
  const { container } = render(<DevelopedPhoto image={new Image()} lut={lut} shown style={{}} onDrawn={onDrawn} />)
  await waitFor(() => expect(container.contains(made.soft)).toBe(true))
  expect(container.contains(made.hard)).toBe(false)
  expect(dispose).toHaveBeenCalledOnce()
  expect(drawn).toHaveBeenCalledWith(lut)
  expect(onDrawn).toHaveBeenCalledExactlyOnceWith({ canvas: made.soft })
})
