import { act, renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { NETWORK_ERROR } from '@/lib/api/client'
import { apiError, mockApi } from '@/test/api'

import {
  DEFAULT_RETRY_AFTER_MS,
  hasOriginal,
  playableCodecs,
  probeVideo,
  retryAfterMs,
  useLongWait,
  useVideo,
  type VideoSources,
} from './video'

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

  it('waits as long as the server says while it makes the light version', async () => {
    mockApi({ [`GET ${URL}`]: () => accepted('7') })
    expect(await probeVideo(URL, new AbortController().signal)).toEqual({ status: 'preparing', retryAfterMs: 7_000 })
  })

  it('waits while the server has too many others to make for the guests of a link', async () => {
    mockApi({ [`GET ${URL}`]: () => apiError(429, 'too_many_files') })
    const answer = await probeVideo(URL, new AbortController().signal)
    expect(answer).toEqual({ status: 'preparing', retryAfterMs: DEFAULT_RETRY_AFTER_MS })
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

describe('hasOriginal', () => {
  it('is said by the server alone, and not when it cannot be asked', async () => {
    const { signal } = new AbortController()
    mockApi({ [`GET ${URL}`]: () => new Response('x', { status: 206, headers: { 'Elea-Has-Light-Version': '?1' } }) })
    expect(await hasOriginal(URL, signal)).toBe(true)
    mockApi({ [`GET ${URL}`]: partial })
    expect(await hasOriginal(URL, signal)).toBe(false)
    mockApi({ [`GET ${URL}`]: () => apiError(404, 'asset_not_found') })
    expect(await hasOriginal(URL, signal)).toBe(false)
  })
})

describe('useVideo', () => {
  const SOURCES = { light: `${URL}&quality=light`, best: URL }
  const LIGHT = `GET ${SOURCES.light}`

  it('plays the light version without a question, then the original', () => {
    const calls = mockApi({})
    const { result } = renderHook(() => useVideo(SOURCES))
    expect(result.current.src).toBe(SOURCES.light)
    act(() => result.current.fail())
    expect(result.current.src).toBe(SOURCES.best)
    expect(calls).toHaveLength(0)
  })

  it('asks again after the wait while the light version is made, until it is ready', async () => {
    vi.useFakeTimers()
    const answers = [accepted('2'), accepted('2')]
    const calls = mockApi({ [LIGHT]: () => answers.shift() ?? partial() })

    const { result } = renderHook(() => useVideo(SOURCES))
    act(() => result.current.fail())
    act(() => result.current.fail())
    expect(result.current).toMatchObject({ state: { status: 'asking' }, src: undefined })
    await act(() => vi.advanceTimersByTimeAsync(0))
    expect(result.current.state).toEqual({ status: 'preparing' })

    await act(() => vi.advanceTimersByTimeAsync(1_999))
    expect(calls).toHaveLength(1)
    await act(() => vi.advanceTimersByTimeAsync(1))
    expect(calls).toHaveLength(2)
    expect(result.current.state).toEqual({ status: 'preparing' })

    await act(() => vi.advanceTimersByTimeAsync(2_000))
    expect(result.current.src).toBe(SOURCES.light)
    expect(calls).toHaveLength(3)

    // The server has it, so the browser is at fault: asking again would never end.
    act(() => result.current.fail())
    expect(result.current.state.status).toBe('failed')
  })

  it('reports why there is none and begins anew on retry', async () => {
    mockApi({ [LIGHT]: () => apiError(404, 'rendition_unavailable') })

    const { result } = renderHook(() => useVideo(SOURCES))
    act(() => result.current.fail())
    act(() => result.current.fail())
    await vi.waitFor(() => expect(result.current.state.status).toBe('failed'))
    expect(result.current).toMatchObject({ state: { error: { code: 'rendition_unavailable' } }, src: undefined })
    act(() => result.current.fail())
    expect(result.current.state.status).toBe('failed')

    act(() => result.current.retry())
    expect(result.current.src).toBe(SOURCES.light)
  })

  it('has no address without sources, and stops asking when they go away', async () => {
    vi.useFakeTimers()
    const calls = mockApi({ [LIGHT]: () => accepted('5') })

    const { result, rerender } = renderHook(({ sources }: { sources?: VideoSources }) => useVideo(sources), {
      initialProps: {},
    })
    expect(result.current.src).toBeUndefined()

    rerender({ sources: SOURCES })
    act(() => result.current.fail())
    act(() => result.current.fail())
    await act(() => vi.advanceTimersByTimeAsync(0))
    expect(calls).toHaveLength(1)
    rerender({})
    await act(() => vi.advanceTimersByTimeAsync(10_000))
    expect(calls).toHaveLength(1)
  })
})

describe('useLongWait', () => {
  it('says so after half a second, and anew for the next wait', () => {
    vi.useFakeTimers()
    const { result, rerender } = renderHook(({ waiting }) => useLongWait(waiting), { initialProps: { waiting: true } })
    act(() => vi.advanceTimersByTime(499))
    expect(result.current).toBe(false)
    act(() => vi.advanceTimersByTime(1))
    expect(result.current).toBe(true)
    rerender({ waiting: false })
    expect(result.current).toBe(false)
    rerender({ waiting: true })
    expect(result.current).toBe(false)
  })
})
