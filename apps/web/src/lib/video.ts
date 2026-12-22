import { useEffect, useState } from 'react'

import { ApiError, errorFrom, NETWORK_ERROR } from '@/lib/api/client'

/** The codecs the server can be told about in `GET /api/assets/{id}/video`. */
export type Codec = 'h264' | 'hevc' | 'vp9' | 'av1' | 'aac' | 'mp3' | 'opus'

/** Media types that stand for each codec in an MP4 file, as the server delivers originals and transcodes. */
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

/** How long to wait for a transcode when the server does not say. */
export const DEFAULT_RETRY_AFTER_MS = 5_000
const MAX_RETRY_AFTER_MS = 60_000

/** `Retry-After` in seconds, kept between one second and a minute. */
export function retryAfterMs(header: string | null): number {
  const seconds = Number(header)
  if (!header || !Number.isFinite(seconds) || seconds < 0) return DEFAULT_RETRY_AFTER_MS
  return Math.min(MAX_RETRY_AFTER_MS, Math.max(1_000, seconds * 1_000))
}

export type VideoState =
  { status: 'checking' } | { status: 'preparing' } | { status: 'ready' } | { status: 'failed'; error: unknown }

/**
 * Asks whether the video at `url` can play now, for its first byte only: `ready`, or `preparing` with the wait
 * before asking again while the server makes a transcode. Failures reject with an `ApiError`.
 */
export async function probeVideo(
  url: string,
  signal: AbortSignal,
): Promise<{ status: 'ready' } | { status: 'preparing'; retryAfterMs: number }> {
  let response: Response
  try {
    response = await fetch(url, { headers: { Range: 'bytes=0-0' }, credentials: 'same-origin', signal })
  } catch (error) {
    if (signal.aborted) throw error
    throw new ApiError(0, NETWORK_ERROR, `${url}: ${String(error)}`)
  }
  if (response.status === 202) {
    return { status: 'preparing', retryAfterMs: retryAfterMs(response.headers.get('Retry-After')) }
  }
  if (!response.ok) throw await errorFrom(url, response)
  await response.body?.cancel()
  return { status: 'ready' }
}

/**
 * Whether the video at `url` plays, asking again while it is being prepared. Nothing is asked while `url` is
 * `undefined`; `retry` asks again after a failure.
 */
export function useVideo(url: string | undefined): { state: VideoState; retry: () => void } {
  const [attempt, setAttempt] = useState(0)
  const [result, setResult] = useState<{ key: string; state: VideoState }>()
  const key = `${url}#${attempt}`

  useEffect(() => {
    if (!url) return
    const controller = new AbortController()
    let timer: ReturnType<typeof setTimeout> | undefined
    const ask = () => {
      probeVideo(url, controller.signal).then(
        (answer) => {
          setResult({ key, state: { status: answer.status } })
          if (answer.status === 'preparing') timer = setTimeout(ask, answer.retryAfterMs)
        },
        (error: unknown) => {
          if (!controller.signal.aborted) setResult({ key, state: { status: 'failed', error } })
        },
      )
    }
    ask()
    return () => {
      controller.abort()
      clearTimeout(timer)
    }
  }, [url, key])

  return {
    state: result?.key === key ? result.state : { status: 'checking' },
    retry: () => setAttempt((current) => current + 1),
  }
}

let detected: Codec[] | undefined

/** The codecs of this browser, found once. */
export const browserCodecs = (): readonly Codec[] => (detected ??= playableCodecs())
