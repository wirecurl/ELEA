import { act, renderHook, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Adjustments, RetouchSpot } from '@/lib/api/schema.gen'
import type { Cut } from '@/lib/close-up'
import { drawDetailed, withDetail } from '@/lib/detail/detailed'
import { draftOf, UNEDITED } from '@/lib/photo-edit'
import { drawRetouch } from '@/lib/retouch/retouched'

import { useCloseUp } from './use-close-up'
import { useDetailed } from './use-detailed'

vi.mock('@/lib/detail/detailed')
vi.mock('@/lib/retouch/retouched')

const canvas = () => document.createElement('canvas')

/** Gives what was asked for once a test says so. */
function answers<T>() {
  const waiting: { resolve: (value: T) => void; reject: (error: Error) => void }[] = []
  return { waiting, ask: () => new Promise<T>((resolve, reject) => waiting.push({ resolve, reject })) }
}

beforeEach(() => {
  vi.mocked(withDetail).mockReset()
  vi.mocked(drawDetailed).mockReset()
  vi.mocked(drawRetouch)
    .mockReset()
    .mockImplementation(async ({ picture }) => ({ spots: [], healed: picture, picture }))
})

describe('the detail of a photo that fits', () => {
  const photo = canvas()
  const shown = (adjustments: Adjustments, waits = false) =>
    renderHook((props) => useDetailed(photo, props.adjustments, 3000, props.waits), {
      initialProps: { adjustments, waits },
    })

  it('is drawn for none but its own amounts, and what was drawn last stays meanwhile', async () => {
    const { waiting, ask } = answers<HTMLCanvasElement>()
    vi.mocked(withDetail).mockImplementation(ask as never)
    const { result, rerender } = shown({ exposure: 1 })
    expect(result.current).toBe(photo)
    rerender({ adjustments: { noise: 10 }, waits: false })
    await waitFor(() => expect(waiting).toHaveLength(1))
    expect(result.current).toBe(photo)
    const [first, second] = [canvas(), canvas()]
    await act(async () => waiting[0].resolve(first))
    expect(result.current).toBe(first)
    rerender({ adjustments: { noise: 10, exposure: 2 }, waits: false })
    expect(waiting).toHaveLength(1)
    rerender({ adjustments: { noise: 20 }, waits: false })
    await waitFor(() => expect(waiting).toHaveLength(2))
    expect(result.current).toBe(first)
    await act(async () => waiting[1].resolve(second))
    expect(result.current).toBe(second)
    expect(vi.mocked(withDetail).mock.calls.at(-1)).toEqual([photo, { noise: 20 }, 3000])
    rerender({ adjustments: {}, waits: false })
    expect(result.current).toBe(photo)
  })

  it('waits until the amounts rest where something else shows them', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    vi.mocked(withDetail).mockResolvedValue(canvas())
    const { rerender } = shown({ noise: 1 }, true)
    await waitFor(() => expect(withDetail).toHaveBeenCalledTimes(1))
    for (const noise of [2, 3, 4]) {
      rerender({ adjustments: { noise }, waits: true })
      await act(() => vi.advanceTimersByTimeAsync(50))
    }
    expect(withDetail).toHaveBeenCalledTimes(1)
    await act(() => vi.advanceTimersByTimeAsync(300))
    expect(withDetail).toHaveBeenCalledTimes(2)
    expect(vi.mocked(withDetail).mock.calls[1][1]).toEqual({ noise: 4 })
    vi.useRealTimers()
  })

  it('leaves the photo as it is when it cannot be drawn', async () => {
    vi.mocked(withDetail).mockRejectedValue(new Error('gone'))
    const { result } = shown({ noise: 10 })
    await waitFor(() => expect(withDetail).toHaveBeenCalled())
    expect(result.current).toBe(photo)
  })
})

describe('the detail of an enlarged photo', () => {
  const SIZE = { width: 6000, height: 4000 }
  const SPOT: RetouchSpot = { radius: 0.01, pieces: [{ points: [[0.4, 0.3]], from: [0.1, 0] }] }
  const NO_SPOTS: RetouchSpot[] = []
  const cut: Cut = {
    whole: { width: 3000, height: 2000 },
    pixels: { left: 100, top: 0, width: 200, height: 100 },
    area: { left: 100 / 3000, top: 0, width: 200 / 3000, height: 100 / 2000 },
  }
  const image = new Image()
  beforeEach(() => {
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (this: HTMLCanvasElement) {
      return { canvas: this, drawImage: () => {} } as never
    })
  })
  const closeUp = (adjustments: Adjustments, retouch = NO_SPOTS) =>
    renderHook(
      (props) => useCloseUp({ image, state: 'loaded' }, cut, draftOf({ ...UNEDITED, ...props }, SIZE), SIZE, 'srgb'),
      {
        initialProps: { adjustments, retouch },
      },
    )

  it('is drawn from some more of the photo, and shows without it as well', async () => {
    const drawn = canvas()
    vi.mocked(drawDetailed).mockResolvedValue(drawn)
    const { result } = closeUp({ noise: 10 })
    await waitFor(() => expect(result.current.state).toBe('loaded'))
    expect(result.current.piece).toEqual({ picture: drawn, area: cut.area })
    const [ground, within, amounts, scale] = vi.mocked(drawDetailed).mock.calls[0]
    expect([ground.width, ground.height]).toEqual([332, 164])
    expect(within).toEqual({ left: 68, top: 0, width: 200, height: 100 })
    expect([amounts.noise, scale]).toEqual([10, 0.5])
    expect(result.current.healed?.picture).toBe(ground)
    expect(result.current.healed?.area.left).toBeCloseTo(32 / 3000)
  })

  it('follows the amounts on the same spots, without saying that anything loads', async () => {
    const { waiting, ask } = answers<HTMLCanvasElement>()
    vi.mocked(drawDetailed).mockImplementation(ask)
    const healed = canvas()
    const retouch = [SPOT]
    vi.mocked(drawRetouch).mockResolvedValue({ spots: retouch, healed, picture: healed })
    const { result, rerender } = closeUp({ noise: 10 }, retouch)
    await waitFor(() => expect(waiting).toHaveLength(1))
    expect(result.current.state).toBe('loading')
    const [first, second] = [canvas(), canvas()]
    await act(async () => waiting[0].resolve(first))
    expect(result.current.piece?.picture).toBe(first)
    rerender({ adjustments: { noise: 20 }, retouch })
    await waitFor(() => expect(waiting).toHaveLength(2))
    expect(result.current).toMatchObject({ piece: { picture: first }, state: 'loaded' })
    await act(async () => waiting[1].resolve(second))
    expect(result.current.piece?.picture).toBe(second)
    expect(drawRetouch).toHaveBeenCalledTimes(1)
    expect(vi.mocked(drawDetailed).mock.calls.map(([ground]) => ground)).toEqual([healed, healed])
  })

  it('fails without taking away what shows, and is tried again with the next amount', async () => {
    const drawn = canvas()
    vi.mocked(drawDetailed).mockResolvedValueOnce(drawn).mockRejectedValueOnce(new Error('gone'))
    const { result, rerender } = closeUp({ noise: 10 })
    await waitFor(() => expect(result.current.state).toBe('loaded'))
    rerender({ adjustments: { noise: 20 }, retouch: NO_SPOTS })
    await waitFor(() => expect(result.current.state).toBe('failed'))
    expect(result.current.piece?.picture).toBe(drawn)
    const next = canvas()
    vi.mocked(drawDetailed).mockResolvedValueOnce(next)
    rerender({ adjustments: { noise: 30 }, retouch: NO_SPOTS })
    await waitFor(() => expect(result.current.piece?.picture).toBe(next))
    expect(result.current.state).toBe('loaded')
  })
})
