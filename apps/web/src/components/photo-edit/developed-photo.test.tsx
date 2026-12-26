import { render, waitFor } from '@testing-library/react'
import { beforeEach, expect, test, vi } from 'vitest'

import type { Lut } from '@/lib/color/lut'
import { painterFor, type Piece } from '@/lib/color/painter'
import { WHOLE } from '@/lib/photo-edit'

import { DevelopedPhoto } from './developed-photo'

vi.mock('@/lib/color/painter')

const lut: Lut = { size: 2, values: new Float32Array(24), shaper: new Float32Array(2) }

const take = vi.fn()
beforeEach(() => {
  take.mockClear()
})

test('goes on without the graphics card once that fails', async () => {
  const made = { hard: document.createElement('canvas'), soft: document.createElement('canvas') }
  const drawn = vi.fn(() => true)
  const dispose = vi.fn()
  vi.mocked(painterFor).mockImplementation((_, soft) =>
    soft
      ? { canvas: made.soft, take, draw: drawn, dispose: () => {} }
      : { canvas: made.hard, take, draw: () => false, dispose },
  )
  const onDrawn = vi.fn()
  const { container } = render(<DevelopedPhoto image={new Image()} lut={lut} shown style={{}} onDrawn={onDrawn} />)
  await waitFor(() => expect(container.contains(made.soft)).toBe(true))
  expect(container.contains(made.hard)).toBe(false)
  expect(dispose).toHaveBeenCalledOnce()
  expect(drawn).toHaveBeenCalledWith(lut)
  expect(onDrawn).toHaveBeenCalledExactlyOnceWith({ picture: made.soft, area: WHOLE })
  expect(take).not.toHaveBeenCalled()
})

test('draws the piece it is given, and each further one', () => {
  const canvas = document.createElement('canvas')
  const steps: string[] = []
  take.mockImplementation(({ area }: Piece) => steps.push(`take ${area.left}`))
  const draw = () => steps.push('draw') > 0
  vi.mocked(painterFor).mockReturnValue({ canvas, take, draw, dispose: () => {} })
  const image = new Image()
  const onDrawn = vi.fn()
  const piece = (left: number): Piece => ({ picture: document.createElement('canvas'), area: { ...WHOLE, left } })
  const photo = (each: Piece) => (
    <DevelopedPhoto image={image} piece={each} lut={lut} shown style={{}} onDrawn={onDrawn} />
  )
  const { rerender } = render(photo(piece(0.1)))
  rerender(photo(piece(0.2)))
  expect(steps).toEqual(['take 0.1', 'draw', 'take 0.2', 'draw'])
  expect(onDrawn).toHaveBeenLastCalledWith({ picture: canvas, area: { ...WHOLE, left: 0.2 } })
})
