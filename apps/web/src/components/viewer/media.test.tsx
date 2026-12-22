import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { errorMessage } from '@/lib/api/errors'
import { ApiError } from '@/lib/api/client'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { withResizeObserver, withWindowLayout } from '@/test/layout'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined)
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockReturnValue(undefined)
})

afterEach(() => {
  restoreWidth()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const clip = entry('v', '2024-06', 20, { kind: 'video', durationMs: 5_000 })
const live = entry('l', '2024-06', 10)
const still = entry('s', '2024-06', 5)
const resource = (id: string, role: 'video' | 'pairedVideo', mimeType: string) => ({
  id,
  role,
  sha256: 'c'.repeat(64),
  size: 9_000_000,
  originalFilename: `${id}.mov`,
  mimeType,
  width: 1920,
  height: 1080,
  durationMs: 5_000,
  cameraRaw: false,
  createdAt: '2026-01-01T00:00:00Z',
})

/** This browser plays no codec it is sure of, so the URL names none. */
const video = (id: string) => `GET /api/assets/${id}/video?codecs=`

function mediaApi(overrides: Record<string, () => Response>) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 3)]),
    'GET /api/timeline?scope=all&month=2024-06': () => json(200, [clip, live, still]),
    'GET /api/assets/v': () => json(200, detail(clip, { resources: [resource('v-r', 'video', 'video/quicktime')] })),
    'GET /api/assets/l': () =>
      json(
        200,
        detail(live, { resources: [...detail(live).resources, resource('l-m', 'pairedVideo', 'video/quicktime')] }),
      ),
    'GET /api/assets/s': () => json(200, detail(still)),
    ...overrides,
  })
}

describe('a video in the viewer', () => {
  it('says the video is being prepared, then plays it with the preview as its poster', async () => {
    const answers = [new Response(null, { status: 202, headers: { 'Retry-After': '1' } })]
    mediaApi({ [video('v')]: () => answers.shift() ?? new Response('x', { status: 206 }) })
    renderApp('/photos/v')

    expect(await screen.findByText(m.video_preparing())).toBeTruthy()
    const player = await waitFor(
      () => {
        const element = document.querySelector('video')
        if (!element) throw new Error('no video yet')
        return element
      },
      { timeout: 3_000 },
    )

    expect(player.getAttribute('src')).toBe('/api/assets/v/video?codecs=')
    expect(player.getAttribute('poster')).toBe('/api/assets/v/preview')
    expect(player.hasAttribute('controls')).toBe(true)
    expect(screen.queryByText(m.video_preparing())).toBeNull()
  })

  it('says why a video cannot play and asks again on request', async () => {
    const answers = [apiError(404, 'rendition_unavailable')]
    const calls = mediaApi({ [video('v')]: () => answers.shift() ?? new Response('x', { status: 206 }) })
    const { user } = renderApp('/photos/v')

    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toContain(errorMessage(new ApiError(404, 'rendition_unavailable', '')))
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    await waitFor(() => expect(document.querySelector('video')).toBeTruthy())
    expect(calls.filter((call) => call.path.includes('/video'))).toHaveLength(2)
  })

  it("keeps its own controls at its foot out from under the viewer's", async () => {
    withWindowLayout()
    const resized = withResizeObserver()
    let actionsHeight = 0
    vi.mocked(Element.prototype.getBoundingClientRect).mockImplementation(function (this: Element) {
      return this.classList.contains('[grid-area:actions]')
        ? DOMRect.fromRect({ x: 400, y: 788 - actionsHeight, width: 200, height: actionsHeight })
        : DOMRect.fromRect({ width: 1000, height: 800 })
    })
    mediaApi({ [video('v')]: () => new Response('x', { status: 206 }) })
    renderApp('/photos/v')
    const viewer = await screen.findByRole('dialog')
    const frame = () => viewer.querySelector<HTMLElement>('[data-viewer-stage] > div > div')
    const top = () => Number.parseFloat(frame()?.style.top ?? '')
    await waitFor(() => expect(top()).toBeCloseTo((800 - 1000 / 1.5) / 2))

    actionsHeight = 60
    act(resized)
    expect(top()).toBeCloseTo((728 - 1000 / 1.5) / 2)
  })

  it('leaves the arrow keys to a focused video, and moves on with them otherwise', async () => {
    mediaApi({ [video('v')]: () => new Response('x', { status: 206 }) })
    const { router, user } = renderApp('/photos/v')
    const player = await waitFor(() => {
      const element = document.querySelector('video')
      if (!element) throw new Error('no video yet')
      return element
    })
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )

    player.focus()
    await user.keyboard('{ArrowRight}')
    expect(router.state.location.pathname).toBe('/photos/v')

    screen.getByRole('dialog').focus()
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/l'))
  })
})

describe('a Live Photo in the viewer', () => {
  it('plays its motion video muted when its badge is pressed, asking for it only then', async () => {
    const calls = mediaApi({ [video('l')]: () => new Response('x', { status: 206 }) })
    const { user } = renderApp('/photos/l')

    const badge = await screen.findByRole('button', { name: m.viewer_live_play() })
    expect(calls.some((call) => call.path.includes('/video'))).toBe(false)
    await user.click(badge)

    const motion = await waitFor(() => {
      const element = document.querySelector('video')
      if (!element) throw new Error('no video yet')
      return element
    })
    expect(motion.muted).toBe(true)
    expect(motion.hasAttribute('controls')).toBe(false)
    await waitFor(() => expect(HTMLMediaElement.prototype.play).toHaveBeenCalled())
  })

  it('moves in sight once zoomed out from its original', async () => {
    withWindowLayout()
    mediaApi({ [video('l')]: () => new Response('x', { status: 206 }) })
    const { user } = renderApp('/photos/l')
    const badge = await screen.findByRole('button', { name: m.viewer_live_play() })

    await user.keyboard('++')
    const original = await waitFor(() => {
      const element = document.querySelector('img[src$="/original"]')
      if (!element) throw new Error('no original yet')
      return element
    })
    fireEvent.load(original)
    await waitFor(() => expect(original.hasAttribute('data-shown')).toBe(true))
    await user.keyboard('0')
    await user.click(badge)

    await waitFor(() => expect(document.querySelector('video')).toBeTruthy())
    // The original stays loaded for the next zoom, but out of the motion's way.
    expect(original.isConnected).toBe(true)
    expect(original.hasAttribute('data-shown')).toBe(false)
  })

  it('shows no badge on a photo without a motion video', async () => {
    mediaApi({})
    renderApp('/photos/s')

    await screen.findByRole('dialog')
    await waitFor(() => expect(document.querySelector('img[src="/api/assets/s/preview"]')).toBeTruthy())
    expect(screen.queryByRole('button', { name: m.viewer_live_play() })).toBeNull()
  })
})
