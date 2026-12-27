import { QueryClient } from '@tanstack/react-query'
import { act, fireEvent, renderHook } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { lockHidden } from '@/lib/hidden-area'
import { apiError, json, mockApi } from '@/test/api'

import { IDLE_LOCK_MS, KEEP_OPEN_MS, useIdleLock } from './use-idle-lock'

const lock = vi.fn()
const lockedElsewhere = vi.fn()
let closed = false
let calls: ReturnType<typeof mockApi>

beforeEach(() => {
  vi.useFakeTimers()
  lock.mockReset()
  lockedElsewhere.mockReset()
  closed = false
  calls = mockApi({
    'GET /api/hidden/assets?limit=1': () =>
      closed ? apiError(403, 'confirmation_required') : json(200, { assets: [], hasMore: false }),
  })
})

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  document.body.replaceChildren()
})

const wait = (milliseconds: number) => act(() => vi.advanceTimersByTimeAsync(milliseconds))

describe('the lock of the hidden area', () => {
  it('locks once nobody has touched the page for as long as the server waits', async () => {
    renderHook(() => useIdleLock(true, lock, lockedElsewhere))

    await wait(IDLE_LOCK_MS - 10_000)
    fireEvent.pointerMove(document.body)
    await wait(IDLE_LOCK_MS - 10_000)
    expect(lock).not.toHaveBeenCalled()
    await wait(20_000)
    expect(lock).toHaveBeenCalled()
  })

  it('tells the server now and then that somebody is there, and locks when it has closed the area', async () => {
    renderHook(() => useIdleLock(true, lock, lockedElsewhere))

    fireEvent.keyDown(document.body)
    expect(calls).toHaveLength(0)
    await wait(KEEP_OPEN_MS)
    for (let count = 0; count < 5; count++) fireEvent.pointerMove(document.body)
    await wait(0)
    expect(calls).toHaveLength(1)
    expect(lock).not.toHaveBeenCalled()

    closed = true
    await wait(KEEP_OPEN_MS)
    fireEvent.pointerMove(document.body)
    await wait(0)
    expect(lock).toHaveBeenCalledOnce()
  })

  it('stays open while a video plays', async () => {
    const video = document.body.appendChild(document.createElement('video'))
    const paused = vi.spyOn(video, 'paused', 'get').mockReturnValue(false)
    renderHook(() => useIdleLock(true, lock, lockedElsewhere))

    await wait(2 * IDLE_LOCK_MS)
    expect(lock).not.toHaveBeenCalled()
    expect(calls.length).toBeGreaterThan(0)
    paused.mockReturnValue(true)
    await wait(IDLE_LOCK_MS + 10_000)
    expect(lock).toHaveBeenCalled()
  })

  it('locks at the first look after the device has slept, whose timers stood still', () => {
    renderHook(() => useIdleLock(true, lock, lockedElsewhere))

    vi.setSystemTime(Date.now() + IDLE_LOCK_MS)
    fireEvent(document, new Event('visibilitychange'))
    expect(lock).toHaveBeenCalledOnce()
    expect(calls).toHaveLength(0)
  })

  it('hears that another tab has locked it, while it is open here', async () => {
    vi.useRealTimers()
    const queryClient = new QueryClient()
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(null, { status: 204 })))
    const { rerender } = renderHook(({ active }) => useIdleLock(active, lock, lockedElsewhere), {
      initialProps: { active: true },
    })

    lockHidden(queryClient)
    await vi.waitFor(() => expect(lockedElsewhere).toHaveBeenCalledOnce())
    expect(lock).not.toHaveBeenCalled()

    rerender({ active: false })
    lockHidden(queryClient)
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(lockedElsewhere).toHaveBeenCalledOnce()
  })

  it('locks when the page goes away, and does nothing while the area is closed', async () => {
    const { rerender } = renderHook(({ active }) => useIdleLock(active, lock, lockedElsewhere), {
      initialProps: { active: true },
    })
    fireEvent(window, new Event('pagehide'))
    expect(lock).toHaveBeenCalledOnce()

    rerender({ active: false })
    fireEvent(window, new Event('pagehide'))
    await wait(2 * IDLE_LOCK_MS)
    expect(lock).toHaveBeenCalledOnce()
  })
})
