import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { formatMonth } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { bucket } from '@/test/timeline'

import { TimelineScrubber } from './scrubber'

const buckets = ['2024-06', '2024-05', '2024-03', '2023-12', '2023-11', '2022-07'].map((month) => bucket(month, 1))

/** Months 500 pixels apart on a page of 3,000, scrolled through a window 500 tall. */
const Scrubber = ({ current, onJump }: { current: number; onJump: (bucket: number) => void }) => (
  <TimelineScrubber
    buckets={buckets}
    current={current}
    onJump={onJump}
    scrollOf={(bucket) => bucket * 500}
    monthAt={(scroll) => Math.min(Math.floor(scroll / 500), buckets.length - 1)}
  />
)

function scrubber(current: number) {
  const onJump = vi.fn<(bucket: number) => void>()
  const view = render(<Scrubber current={current} onJump={onJump} />)
  const slider = screen.getByLabelText(m.timeline_scrubber())
  slider.focus()
  return { onJump, slider, view }
}

afterEach(() => {
  vi.restoreAllMocks()
  vi.useRealTimers()
})

/** A scrubber 524 pixels tall, so its track is 500, beside a page that scrolls by 2,500. */
function measured() {
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(524)
  vi.spyOn(document.documentElement, 'scrollHeight', 'get').mockReturnValue(2500 + window.innerHeight)
}

describe('timeline scrubber', () => {
  it('sets each year as far down as its months are on the page', () => {
    measured()
    scrubber(0)
    // 2023 begins with the fourth month, 1,500 pixels down the page: three fifths of the way.
    expect(screen.getByText('2023').style.top).toBe(`${12 + 300}px`)
    expect(screen.getByText('2024').style.top).toBe('12px')
  })

  it('shows while the page moves, and a quarter of a second after it stops hides again', () => {
    vi.useFakeTimers()
    const { view } = scrubber(0)
    const root = () => view.container.firstElementChild
    expect(root()?.hasAttribute('data-shown')).toBe(false)

    act(() => {
      window.dispatchEvent(new Event('scroll'))
      vi.advanceTimersByTime(100)
    })
    expect(root()?.hasAttribute('data-shown')).toBe(true)
    act(() => vi.advanceTimersByTime(250))
    expect(root()?.hasAttribute('data-shown')).toBe(false)
  })

  it('names the month the pointer rests on, and shows while it does', () => {
    measured()
    const { view } = scrubber(0)
    const control = view.container.querySelector<HTMLElement>('[data-orientation="vertical"]:not([role])')
    const strip = control ?? document.body
    fireEvent.pointerEnter(strip)
    // Half way down the track is half way down the page, 1,250 pixels, in the third month.
    fireEvent.pointerMove(strip, { clientY: 12 + 250, buttons: 0 })
    expect(screen.getByText(formatMonth('2024-03'))).toBeTruthy()
    expect(view.container.firstElementChild?.hasAttribute('data-shown')).toBe(true)

    fireEvent.pointerLeave(strip)
    expect(screen.queryByText(formatMonth('2024-03'))).toBeNull()
    expect(view.container.firstElementChild?.hasAttribute('data-shown')).toBe(false)
  })

  it('moves the page as far down as the strip is pressed', () => {
    measured()
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => undefined)
    const { slider, view } = scrubber(0)
    const strip = view.container.querySelector<HTMLElement>('[data-orientation="vertical"]:not([role])')
    vi.spyOn(strip ?? document.body, 'getBoundingClientRect').mockReturnValue(
      DOMRect.fromRect({ width: 40, height: 524 }),
    )
    const thumb = slider.parentElement ?? document.body
    vi.spyOn(thumb, 'getBoundingClientRect').mockReturnValue(DOMRect.fromRect({ width: 3, height: 24 }))
    fireEvent.pointerDown(strip ?? document.body, { clientY: 12 + 400, button: 0, buttons: 1, pointerId: 1 })
    // Four fifths of the way down the track is four fifths of the way down the page.
    expect(scroll).toHaveBeenLastCalledWith({ top: 2000 })
  })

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
    view.rerender(<Scrubber current={4} onJump={onJump} />)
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
