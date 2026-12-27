import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { BATCH_KEY } from '@/lib/commands/use-batched-command'
import { FakeEventSource } from '@/test/event-source'

import { useLiveUpdates } from './live-updates'

const latest = () => FakeEventSource.opened.at(-1)

beforeEach(() => {
  vi.useFakeTimers()
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

function setup() {
  const queryClient = new QueryClient()
  for (const key of [
    ['timeline', 'library', 'all', null, null, null, null, null, 'buckets'],
    ['timeline', 'library', 'all', null, 'a-person', null, null, null, 'buckets'],
    ['timeline', 'search', { q: 'cake', people: ['a-person'] }],
    ['timeline', 'search', { q: 'cake' }],
    ['people', 'list', 'all'],
    ['assets', 'a'],
    ['trash'],
    ['albums'],
    ['duplicates'],
    ['libraries', 'invitations'],
    ['libraries', 'rules'],
    ['notices'],
    ['me'],
    ['devices'],
  ]) {
    queryClient.setQueryData(key, [])
  }
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  )
  const hook = renderHook(() => useLiveUpdates(), { wrapper })
  const stale = (key: unknown[]) => queryClient.getQueryState(key)?.isInvalidated
  return { queryClient, stale, ...hook }
}

function show(state: DocumentVisibilityState) {
  vi.spyOn(document, 'visibilityState', 'get').mockReturnValue(state)
  act(() => void document.dispatchEvent(new Event('visibilitychange')))
}

describe('useLiveUpdates', () => {
  it('fetches the library again once the sequence number moves and the burst settles', async () => {
    const { stale } = setup()
    expect(latest()?.url).toBe('/api/events')

    act(() => latest()?.change(7))
    await act(() => vi.advanceTimersByTimeAsync(1_000))
    expect(stale(['trash'])).toBe(false)

    act(() => {
      latest()?.change(8)
      latest()?.change(9)
    })
    await act(() => vi.advanceTimersByTimeAsync(100))
    expect(stale(['trash'])).toBe(false)
    await act(() => vi.advanceTimersByTimeAsync(300))

    expect([
      stale(['timeline', 'library', 'all', null, null, null, null, null, 'buckets']),
      stale(['trash']),
      stale(['albums']),
    ]).toEqual([true, true, true])
    expect([stale(['me']), stale(['devices'])]).toEqual([false, false])
  })

  it('waits for the rest of a change that this client sends in batches', async () => {
    const { queryClient, stale } = setup()
    let answer: () => void = () => undefined
    const batch = queryClient.getMutationCache().build(queryClient, {
      mutationKey: BATCH_KEY,
      mutationFn: () => new Promise<void>((resolve) => (answer = resolve)),
    })
    act(() => latest()?.change(7))
    act(() => void batch.execute(undefined))
    act(() => latest()?.change(8))
    await act(() => vi.advanceTimersByTimeAsync(5_000))
    expect(stale(['trash'])).toBe(false)

    answer()
    await act(() => vi.advanceTimersByTimeAsync(300))
    expect(stale(['trash'])).toBe(true)
  })

  it('fetches suggested duplicates, invitations, contribution rules and notices again too', async () => {
    const { stale } = setup()
    act(() => latest()?.change(7))
    act(() => latest()?.change(8))
    await act(() => vi.advanceTimersByTimeAsync(1_000))

    expect([
      stale(['duplicates']),
      stale(['libraries', 'invitations']),
      stale(['libraries', 'rules']),
      stale(['notices']),
    ]).toEqual([true, true, true, true])
  })

  it('fetches only people, their photos and the albums again when nothing else changed, and not for every photo', async () => {
    const { queryClient, stale } = setup()
    const invalidated = vi.spyOn(queryClient, 'invalidateQueries')
    act(() => latest()?.change(7, 5))
    for (let seq = 8; seq < 12; seq += 1) {
      act(() => latest()?.change(seq, 5))
      await act(() => vi.advanceTimersByTimeAsync(1_000))
    }
    expect(invalidated).not.toHaveBeenCalled()
    await act(() => vi.advanceTimersByTimeAsync(1_000))

    expect([
      stale(['people', 'list', 'all']),
      stale(['assets', 'a']),
      stale(['albums']),
      stale(['timeline', 'library', 'all', null, 'a-person', null, null, null, 'buckets']),
      stale(['timeline', 'search', { q: 'cake', people: ['a-person'] }]),
    ]).toEqual([true, true, true, true, true])
    expect([
      stale(['timeline', 'library', 'all', null, null, null, null, null, 'buckets']),
      stale(['timeline', 'search', { q: 'cake' }]),
      stale(['trash']),
    ]).toEqual([false, false, false])

    act(() => latest()?.change(12, 12))
    await act(() => vi.advanceTimersByTimeAsync(300))
    expect(stale(['trash'])).toBe(true)
  })

  it('leaves reconnecting to the browser while it does so itself', async () => {
    setup()
    act(() => latest()?.fail(FakeEventSource.CONNECTING))
    await act(() => vi.advanceTimersByTimeAsync(120_000))

    expect(FakeEventSource.opened).toHaveLength(1)
  })

  it('opens a refused stream again after checking the session, and catches up on what it missed', async () => {
    const { stale } = setup()
    act(() => latest()?.change(7))

    act(() => latest()?.fail(FakeEventSource.CLOSED))
    expect(stale(['me'])).toBe(true)
    await act(() => vi.advanceTimersByTimeAsync(1_999))
    expect(FakeEventSource.opened).toHaveLength(1)
    await act(() => vi.advanceTimersByTimeAsync(1))
    expect(FakeEventSource.opened).toHaveLength(2)

    act(() => latest()?.fail(FakeEventSource.CLOSED))
    await act(() => vi.advanceTimersByTimeAsync(4_999))
    expect(FakeEventSource.opened).toHaveLength(2)
    await act(() => vi.advanceTimersByTimeAsync(1))
    expect(FakeEventSource.opened).toHaveLength(3)

    act(() => latest()?.change(7))
    await act(() => vi.advanceTimersByTimeAsync(1_000))
    expect(stale(['trash'])).toBe(false)
    act(() => latest()?.change(12))
    await act(() => vi.advanceTimersByTimeAsync(1_000))
    expect(stale(['trash'])).toBe(true)
  })

  it('stops listening some time after the page goes out of sight, and catches up when it is back', async () => {
    const { stale } = setup()
    act(() => latest()?.change(7))

    show('hidden')
    await act(() => vi.advanceTimersByTimeAsync(9_999))
    expect(latest()?.readyState).toBe(FakeEventSource.OPEN)
    await act(() => vi.advanceTimersByTimeAsync(1))
    expect(latest()?.readyState).toBe(FakeEventSource.CLOSED)
    await act(() => vi.advanceTimersByTimeAsync(120_000))
    expect(FakeEventSource.opened).toHaveLength(1)

    show('visible')
    expect(FakeEventSource.opened).toHaveLength(2)
    act(() => latest()?.change(7))
    await act(() => vi.advanceTimersByTimeAsync(1_000))
    expect(stale(['trash'])).toBe(false)

    show('hidden')
    await act(() => vi.advanceTimersByTimeAsync(10_000))
    show('visible')
    act(() => latest()?.change(9))
    await act(() => vi.advanceTimersByTimeAsync(1_000))
    expect(stale(['trash'])).toBe(true)
  })

  it('goes on listening through a short look at another tab', async () => {
    setup()
    act(() => latest()?.change(7))

    show('hidden')
    await act(() => vi.advanceTimersByTimeAsync(5_000))
    show('visible')
    await act(() => vi.advanceTimersByTimeAsync(60_000))

    expect(FakeEventSource.opened).toHaveLength(1)
    expect(latest()?.readyState).toBe(FakeEventSource.OPEN)
  })

  it('listens for the first time when a page opened out of sight is shown, and fetches again what it has', async () => {
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    const { stale } = setup()
    expect(FakeEventSource.opened).toHaveLength(0)

    show('visible')
    act(() => latest()?.change(7))
    await act(() => vi.advanceTimersByTimeAsync(300))

    expect(FakeEventSource.opened).toHaveLength(1)
    expect(stale(['trash'])).toBe(true)
  })

  it('does not open a refused stream again until the page is in sight, and then at once', async () => {
    setup()
    act(() => latest()?.fail(FakeEventSource.CLOSED))
    show('hidden')
    await act(() => vi.advanceTimersByTimeAsync(1_000))
    show('visible')
    expect(FakeEventSource.opened).toHaveLength(2)
    await act(() => vi.advanceTimersByTimeAsync(60_000))
    expect(FakeEventSource.opened).toHaveLength(2)

    show('hidden')
    act(() => latest()?.fail(FakeEventSource.CLOSED))
    await act(() => vi.advanceTimersByTimeAsync(120_000))
    expect(FakeEventSource.opened).toHaveLength(2)
  })

  it('ignores events it cannot read', async () => {
    const { stale } = setup()
    act(() => {
      latest()?.change(7)
      latest()?.dispatchEvent(new MessageEvent('change', { data: 'not json' }))
      latest()?.dispatchEvent(new MessageEvent('change', { data: '{"seq":"8"}' }))
    })
    await act(() => vi.advanceTimersByTimeAsync(1_000))

    expect(stale(['trash'])).toBe(false)
  })

  it('closes the stream when the user leaves the signed-in app', () => {
    const { unmount } = setup()
    const stream = latest()

    unmount()

    expect(stream?.readyState).toBe(FakeEventSource.CLOSED)
    show('visible')
    expect(FakeEventSource.opened).toHaveLength(1)
  })
})
