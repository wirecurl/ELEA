import { act, renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { NETWORK_ERROR } from '@/lib/api/client'
import { apiError, mockApi } from '@/test/api'

import { DEFAULT_RETRY_AFTER_MS, playableCodecs, probeVideo, retryAfterMs, useVideo } from './video'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

const URL = '/api/assets/a/video?codecs=h264'
const accepted = (retryAfter?: string) =>
  new Response(null, { status: 202, headers: retryAfter ? { 'Retry-After': retryAfter } : {} })
const partial = () => new Response('x', { status: 206 })

describe('playableCodecs', () => {
  it('takes the codecs the media element is sure about', () => {
    const answers: Record<string, string> = {
      'video/mp4; codecs="avc1.640028"': 'probably',
      'video/mp4; codecs="hev1.1.6.L120.90"': 'probably',
      'video/mp4; codecs="vp09.00.40.08"': 'maybe',
      'audio/mp4; codecs="mp4a.40.2"': 'probably',
      'audio/mp4; codecs="opus"': 'probably',
    }
    expect(playableCodecs({ canPlayType: (type) => answers[type] ?? '' })).toEqual(['h264', 'hevc', 'aac', 'opus'])
  })

  it('also takes what Media Source Extensions support', () => {
    const support = {
      canPlayType: () => '',
      isTypeSupported: (type: string) => type.includes('av01') || type.includes('mp4a.6B'),
    }
    expect(playableCodecs(support)).toEqual(['av1', 'mp3'])
  })

  it('is empty for a browser that plays nothing', () => {
    expect(playableCodecs({ canPlayType: () => '' })).toEqual([])
  })
})

describe('retryAfterMs', () => {
  it('reads seconds and keeps them between a second and a minute', () => {
    expect(retryAfterMs('5')).toBe(5_000)
    expect(retryAfterMs('0')).toBe(1_000)
    expect(retryAfterMs('3600')).toBe(60_000)
  })

  it('falls back when the header is missing or not seconds', () => {
    for (const header of [null, '', 'soon', '-1', 'Wed, 21 Oct 2026 07:28:00 GMT']) {
      expect(retryAfterMs(header), String(header)).toBe(DEFAULT_RETRY_AFTER_MS)
    }
  })
})

describe('probeVideo', () => {
  it('asks for the first byte only and is ready when it comes', async () => {
    mockApi({ [`GET ${URL}`]: partial })

    expect(await probeVideo(URL, new AbortController().signal)).toEqual({ status: 'ready' })
    const [, init] = vi.mocked(fetch).mock.calls[0] ?? []
    expect(new Headers(init?.headers).get('Range')).toBe('bytes=0-0')
  })

  it('waits as long as the server says while it prepares a transcode', async () => {
    mockApi({ [`GET ${URL}`]: () => accepted('7') })
    expect(await probeVideo(URL, new AbortController().signal)).toEqual({ status: 'preparing', retryAfterMs: 7_000 })
  })

  it('rejects with the error the server names, or a network error', async () => {
    mockApi({ [`GET ${URL}`]: () => apiError(404, 'rendition_unavailable') })
    await expect(probeVideo(URL, new AbortController().signal)).rejects.toMatchObject({
      code: 'rendition_unavailable',
    })

    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')))
    await expect(probeVideo(URL, new AbortController().signal)).rejects.toMatchObject({ code: NETWORK_ERROR })
  })
})

describe('useVideo', () => {
  it('asks again after the wait while the transcode is made, until it is ready', async () => {
    vi.useFakeTimers()
    const answers = [accepted('5'), accepted('5'), partial()]
    const calls = mockApi({ [`GET ${URL}`]: () => answers.shift() ?? partial() })

    const { result } = renderHook(() => useVideo(URL))
    expect(result.current.state).toEqual({ status: 'checking' })
    await act(() => vi.advanceTimersByTimeAsync(0))
    expect(result.current.state).toEqual({ status: 'preparing' })

    await act(() => vi.advanceTimersByTimeAsync(4_999))
    expect(calls).toHaveLength(1)
    await act(() => vi.advanceTimersByTimeAsync(1))
    expect(calls).toHaveLength(2)
    expect(result.current.state).toEqual({ status: 'preparing' })

    await act(() => vi.advanceTimersByTimeAsync(5_000))
    expect(result.current.state).toEqual({ status: 'ready' })
    expect(calls).toHaveLength(3)
  })

  it('reports a failure and asks again on retry', async () => {
    const answers = [apiError(500, 'internal'), partial()]
    mockApi({ [`GET ${URL}`]: () => answers.shift() ?? partial() })

    const { result } = renderHook(() => useVideo(URL))
    await vi.waitFor(() => expect(result.current.state.status).toBe('failed'))
    expect(result.current.state).toMatchObject({ error: { code: 'internal' } })

    act(() => result.current.retry())
    expect(result.current.state).toEqual({ status: 'checking' })
    await vi.waitFor(() => expect(result.current.state).toEqual({ status: 'ready' }))
  })

  it('asks nothing without a URL, and stops asking when it goes away', async () => {
    vi.useFakeTimers()
    const calls = mockApi({ [`GET ${URL}`]: () => accepted('5') })

    const { result, rerender, unmount } = renderHook(({ url }: { url?: string }) => useVideo(url), {
      initialProps: {},
    })
    await act(() => vi.advanceTimersByTimeAsync(10_000))
    expect(calls).toHaveLength(0)
    expect(result.current.state).toEqual({ status: 'checking' })

    rerender({ url: URL })
    await act(() => vi.advanceTimersByTimeAsync(0))
    expect(calls).toHaveLength(1)
    unmount()
    await act(() => vi.advanceTimersByTimeAsync(10_000))
    expect(calls).toHaveLength(1)
  })
})
