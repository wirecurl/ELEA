import { useEffect, useState } from 'react'

import { isApiError, probe } from '@/lib/api/client'

/** The codecs the server can be told about in `GET /api/assets/{id}/video`. */
export type Codec = 'h264' | 'hevc' | 'vp9' | 'av1' | 'aac' | 'mp3' | 'opus'

/** Media types that stand for each codec in an MP4 file, as the server delivers videos. */
const MEDIA_TYPES: Record<Codec, string[]> = {
  h264: ['video/mp4; codecs="avc1.640028"'],
  hevc: ['video/mp4; codecs="hvc1.1.6.L120.90"', 'video/mp4; codecs="hev1.1.6.L120.90"'],
  vp9: ['video/mp4; codecs="vp09.00.40.08"'],
  av1: ['video/mp4; codecs="av01.0.08M.08"'],
  aac: ['audio/mp4; codecs="mp4a.40.2"'],
  mp3: ['audio/mp4; codecs="mp4a.6B"', 'audio/mp4; codecs="mp3"'],
  opus: ['audio/mp4; codecs="opus"'],
}

export interface CodecSupport {
  canPlayType: (type: string) => string
  isTypeSupported?: (type: string) => boolean
}

function browserSupport(): CodecSupport {
  const video = document.createElement('video')
  return {
    canPlayType: (type) => video.canPlayType(type),
    isTypeSupported: globalThis.MediaSource ? (type) => MediaSource.isTypeSupported(type) : undefined,
  }
}

/** The codecs this browser plays. `maybe` from `canPlayType` is too weak a promise to send the original for. */
export function playableCodecs(support: CodecSupport = browserSupport()): Codec[] {
  const plays = (type: string) => support.canPlayType(type) === 'probably' || support.isTypeSupported?.(type) === true
  return Object.entries(MEDIA_TYPES).flatMap(([codec, types]) => (types.some(plays) && isCodec(codec) ? [codec] : []))
}

const isCodec = (value: string): value is Codec => value in MEDIA_TYPES

/** How long to wait for a light version when the server does not say. */
export const DEFAULT_RETRY_AFTER_MS = 5_000
const MAX_RETRY_AFTER_MS = 60_000

/** `Retry-After` in seconds, kept between one second and a minute. */
export function retryAfterMs(header: string | null): number {
  const seconds = Number(header)
  if (!header || !Number.isFinite(seconds) || seconds < 0) return DEFAULT_RETRY_AFTER_MS
  return Math.min(MAX_RETRY_AFTER_MS, Math.max(1_000, seconds * 1_000))
}

/** The addresses of a video. */
export interface VideoSources {
  /** The light version, or the original where that is light itself. */
  light: string
  /** The original if the browser decodes it, else the light version. */
  best: string
}

/**
 * Where a video plays from. The browser plays the light version without a question first; only when that and the
 * original both fail is the server asked why, which prepares the light version or names the error.
 */
export type VideoState =
  | { status: 'playable'; from: keyof VideoSources }
  | { status: 'asking' }
  | { status: 'preparing' }
  | { status: 'failed'; error: unknown }

/**
 * Asks whether the light version at `url` can play now, for its first byte only: `ready`, or `preparing` with the wait
 * before asking again while the server makes it, or has too many others to make first. Failures reject with an `ApiError`.
 */
export async function probeVideo(
  url: string,
  signal: AbortSignal,
): Promise<{ status: 'ready' } | { status: 'preparing'; retryAfterMs: number }> {
  const response = await probe(url, signal).catch((error: unknown) => {
    if (isApiError(error, 'too_many_files')) return undefined
    throw error
  })
  if (!response) return { status: 'preparing', retryAfterMs: DEFAULT_RETRY_AFTER_MS }
  if (response.status === 202) {
    return { status: 'preparing', retryAfterMs: retryAfterMs(response.headers.get('Retry-After')) }
  }
  return { status: 'ready' }
}

/** Whether the best version is an original that the light version, which plays now, stands in for. */
export async function hasOriginal(best: string, signal: AbortSignal): Promise<boolean> {
  try {
    return (await probe(best, signal)).headers.has('Elea-Has-Light-Version')
  } catch {
    return false
  }
}

const FIRST: VideoState = { status: 'playable', from: 'light' }

/**
 * Where the video with these sources plays from. `fail` says that the browser could not begin to play what it was
 * given; `retry` begins anew after a failure. Nothing is asked without sources.
 */
export function useVideo(sources: VideoSources | undefined): {
  state: VideoState
  /** The address for the browser while it is playable. */
  src: string | undefined
  fail: () => void
  retry: () => void
} {
  const [attempt, setAttempt] = useState(0)
  const [result, setResult] = useState<{ key: string; state: VideoState; asked: boolean }>()
  const light = sources?.light
  const key = `${light}#${attempt}`
  const { state, asked } = result?.key === key ? result : { state: FIRST, asked: false }
  const isAsking = state.status === 'asking' || state.status === 'preparing'

  useEffect(() => {
    if (!light || !isAsking) return
    const controller = new AbortController()
    let timer: ReturnType<typeof setTimeout> | undefined
    const ask = () => {
      probeVideo(light, controller.signal).then(
        (answer) => {
          if (answer.status === 'ready') return setResult({ key, state: FIRST, asked: true })
          setResult({ key, state: { status: 'preparing' }, asked: false })
          timer = setTimeout(ask, answer.retryAfterMs)
        },
        (error: unknown) => {
          if (!controller.signal.aborted) setResult({ key, state: { status: 'failed', error }, asked: true })
        },
      )
    }
    ask()
    return () => {
      controller.abort()
      clearTimeout(timer)
    }
  }, [light, key, isAsking])

  return {
    state,
    src: sources && state.status === 'playable' ? sources[state.from] : undefined,
    fail: () => {
      if (state.status !== 'playable') return
      const next: VideoState = asked
        ? { status: 'failed', error: new Error('the browser cannot play the light version') }
        : state.from === 'light'
          ? { status: 'playable', from: 'best' }
          : { status: 'asking' }
      setResult({ key, state: next, asked })
    },
    retry: () => setAttempt((current) => current + 1),
  }
}

/** How long something may take before a sign that it is under way. */
const PATIENCE_MS = 500

/** Whether `waiting` has lasted long enough to say so. */
export function useLongWait(waiting: boolean): boolean {
  const [isLong, setIsLong] = useState(false)
  if (!waiting && isLong) setIsLong(false)
  useEffect(() => {
    if (!waiting) return
    const timer = setTimeout(() => setIsLong(true), PATIENCE_MS)
    return () => clearTimeout(timer)
  }, [waiting])
  return waiting && isLong
}

let detected: Codec[] | undefined

/** The codecs of this browser, found once. */
export const browserCodecs = (): readonly Codec[] => (detected ??= playableCodecs())
