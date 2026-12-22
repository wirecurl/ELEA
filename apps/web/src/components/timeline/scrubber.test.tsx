import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { formatMonth } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { bucket } from '@/test/timeline'

import { TimelineScrubber } from './scrubber'

const buckets = ['2024-06', '2024-05', '2024-03', '2023-12', '2023-11', '2022-07'].map((month) => bucket(month, 1))

function scrubber(current: number) {
  const onJump = vi.fn<(bucket: number) => void>()
  const view = render(<TimelineScrubber buckets={buckets} current={current} onJump={onJump} />)
  const slider = screen.getByLabelText(m.timeline_scrubber())
  slider.focus()
  return { onJump, slider, view }
}

describe('timeline scrubber', () => {
  it('names the month in view', () => {
    const { slider } = scrubber(2)
    expect(slider.getAttribute('aria-valuetext')).toBe(formatMonth('2024-03'))
  })

  it('goes to older months downwards and newer ones upwards', () => {
    const { onJump, slider } = scrubber(2)
    fireEvent.keyDown(slider, { key: 'ArrowDown' })
    expect(onJump).toHaveBeenLastCalledWith(3)
    fireEvent.keyDown(slider, { key: 'ArrowUp' })
    expect(onJump).toHaveBeenLastCalledWith(2)
  })

  it('adds up keys pressed before the timeline has moved', () => {
    const { onJump, slider } = scrubber(0)
    fireEvent.keyDown(slider, { key: 'ArrowDown' })
    fireEvent.keyDown(slider, { key: 'ArrowDown' })
    fireEvent.keyDown(slider, { key: 'ArrowDown' })
    expect(onJump.mock.calls).toEqual([[1], [2], [3]])
    expect(slider.getAttribute('aria-valuetext')).toBe(formatMonth('2023-12'))
  })

  it('follows the timeline once it has moved', () => {
    const { onJump, slider, view } = scrubber(0)
    fireEvent.keyDown(slider, { key: 'ArrowDown' })
    view.rerender(<TimelineScrubber buckets={buckets} current={4} onJump={onJump} />)
    expect(slider.getAttribute('aria-valuetext')).toBe(formatMonth('2023-11'))
  })

  it('goes to the newest month with Home and the oldest with End', () => {
    const { onJump, slider } = scrubber(2)
    fireEvent.keyDown(slider, { key: 'End' })
    expect(onJump).toHaveBeenLastCalledWith(5)
    fireEvent.keyDown(slider, { key: 'Home' })
    expect(onJump).toHaveBeenLastCalledWith(0)
    expect(onJump).toHaveBeenCalledTimes(2)
  })

  it('stops at either end', () => {
    const { onJump, slider } = scrubber(0)
    fireEvent.keyDown(slider, { key: 'ArrowUp' })
    fireEvent.keyDown(slider, { key: 'PageUp' })
    expect(onJump).not.toHaveBeenCalled()
  })
})
