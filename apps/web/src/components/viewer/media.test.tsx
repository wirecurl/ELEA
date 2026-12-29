import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { errorMessage } from '@/lib/api/errors'
import { ApiError } from '@/lib/api/client'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, serverApi, shellApi } from '@/test/app'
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
const resource = (id: string) => ({
  id,
  role: 'video' as const,
  sha256: 'c'.repeat(64),
  size: 9_000_000,
  originalFilename: `${id}.mov`,
  mimeType: 'video/quicktime',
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
    ...serverApi,
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 3)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [clip, live, still]),
    'GET /api/assets/v': () => json(200, detail(clip, { resources: [resource('v-r')] })),
    'GET /api/assets/l': () => json(200, detail(live, { livePhoto: true })),
    'GET /api/assets/s': () => json(200, detail(still)),
    ...overrides,
  })
}

const LIGHT = '/api/assets/v/video?codecs=&quality=light'
const BEST = '/api/assets/v/video?codecs='
/** What the server answers when it is asked for the best version after the light one began. */
const heavy = () => new Response('x', { status: 206, headers: { 'Elea-Has-Light-Version': '?1' } })

const shownVideo = () =>
  waitFor(() => {
    const element = document.querySelector('video')
    if (!element) throw new Error('no video yet')
    return element
  })

/** As the browser does once the first picture is there and it plays. */
function begin(player: HTMLVideoElement) {
  fireEvent.loadedData(player)
  fireEvent.play(player)
  fireEvent.playing(player)
}

describe('a video in the viewer', () => {
  it('plays from its light version at once, over its still and without a question first', async () => {
    const calls = mediaApi({ [video('v')]: () => new Response('x', { status: 206 }) })
    renderApp('/photos/v')

    const player = await shownVideo()
    expect(player.getAttribute('src')).toBe(LIGHT)
    expect(player.getAttribute('preload')).toBe('auto')
    expect(player.hasAttribute('controls')).toBe(true)
    expect(document.querySelector('img[src="/api/assets/v/preview"]')).toBeTruthy()
    expect(calls.some((call) => call.path.includes('/video'))).toBe(false)

    begin(player)
    await waitFor(() => expect(calls.filter((call) => call.path === BEST)).toHaveLength(1))
    fireEvent.playing(player)
    expect(calls.filter((call) => call.path.includes('/video'))).toHaveLength(1)
  })

  it('plays the original while the light version is missing, and waits when it cannot', async () => {
    const answers = [new Response(null, { status: 202, headers: { 'Retry-After': '1' } })]
    mediaApi({ [`GET ${LIGHT}`]: () => answers.shift() ?? new Response('x', { status: 206 }) })
    renderApp('/photos/v')

    const player = await shownVideo()
    fireEvent.play(player)
    fireEvent.error(player)
    expect(player.getAttribute('src')).toBe(BEST)
    fireEvent.loadStart(player)
    expect(player.play, 'it was to play').toHaveBeenCalledTimes(1)
    fireEvent.error(player)
    expect(await screen.findByText(m.video_preparing())).toBeTruthy()
    expect(document.querySelector('video')).toBeNull()

    const prepared = await waitFor(shownVideo, { timeout: 3_000 })
    expect(prepared.getAttribute('src')).toBe(LIGHT)
    fireEvent.loadStart(prepared)
    expect(prepared.play).toHaveBeenCalledTimes(2)
    expect(screen.queryByText(m.video_preparing())).toBeNull()
  })

  it('says why a video cannot play and tries again on request', async () => {
    mediaApi({ [`GET ${LIGHT}`]: () => apiError(404, 'rendition_unavailable') })
    const { user } = renderApp('/photos/v')
    fireEvent.error(await shownVideo())
    fireEvent.error(await shownVideo())

    const alert = await screen.findByRole('alert')
    expect(alert.textContent).toContain(errorMessage(new ApiError(404, 'rendition_unavailable', '')))
    await user.click(screen.getByRole('button', { name: m.error_retry() }))
    expect((await shownVideo()).getAttribute('src')).toBe(LIGHT)
  })

  it('stays with a video that breaks off in the middle, where the browser goes on by itself', async () => {
    mediaApi({ [video('v')]: () => new Response('x', { status: 206 }) })
    renderApp('/photos/v')
    const player = await shownVideo()
    begin(player)
    fireEvent.error(player)
    expect(player.getAttribute('src')).toBe(LIGHT)
  })

  it('offers the original once the light version plays, and goes on at the same place', async () => {
    mediaApi({ [video('v')]: heavy })
    const { user, router } = renderApp('/photos/v')
    const player = await shownVideo()
    const speed = await screen.findByRole('button', { name: m.video_speed_now({ speed: '1×' }) })
    await user.click(speed)
    expect(screen.queryByRole('menuitemradio', { name: m.video_quality_original() })).toBeNull()
    begin(player)
    const original = await screen.findByRole('menuitemradio', { name: m.video_quality_original() })
    expect(original.getAttribute('aria-checked')).toBe('false')

    player.currentTime = 2.5
    await user.click(original)
    expect(player.getAttribute('src')).toBe(`${BEST}#t=2.5`)
    fireEvent.loadStart(player)
    expect(player.play).toHaveBeenCalledTimes(1)

    // Until the viewer closes, but from its start.
    await act(() => router.navigate({ to: '/photos/$assetId', params: { assetId: 's' } }))
    await waitFor(() => expect(document.querySelector('video')).toBeNull())
    await act(() => router.navigate({ to: '/photos/$assetId', params: { assetId: 'v' } }))
    expect((await shownVideo()).getAttribute('src')).toBe(BEST)
  })

  it('goes back to the light version when the original does not play after all', async () => {
    mediaApi({ [video('v')]: heavy })
    const { user } = renderApp('/photos/v')
    const player = await shownVideo()
    begin(player)
    await user.click(await screen.findByRole('button', { name: m.video_speed_now({ speed: '1×' }) }))
    await user.click(await screen.findByRole('menuitemradio', { name: m.video_quality_original() }))
    begin(player)
    fireEvent.error(player)
    expect(player.getAttribute('src')).toBe(`${LIGHT}#t=0`)
    await user.click(await screen.findByRole('button', { name: m.video_speed_now({ speed: '1×' }) }))
    expect(screen.queryByRole('menuitemradio', { name: m.video_quality_original() })).toBeNull()
  })

  it('offers nothing where the light version is the original', async () => {
    const calls = mediaApi({ [video('v')]: () => new Response('x', { status: 206 }) })
    const { user } = renderApp('/photos/v')
    begin(await shownVideo())
    await waitFor(() => expect(calls.some((call) => call.path === BEST)).toBe(true))
    await user.click(await screen.findByRole('button', { name: m.video_speed_now({ speed: '1×' }) }))
    expect(await screen.findByRole('menuitemradio', { name: '1×' })).toBeTruthy()
    expect(screen.queryByRole('menuitemradio', { name: m.video_quality_original() })).toBeNull()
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

  /** The video of `v`, once it can play, at 30 of 60 seconds. */
  async function playable() {
    mediaApi({ [video('v')]: () => new Response('x', { status: 206 }) })
    const app = renderApp('/photos/v')
    const button = await screen.findByRole('button', { name: m.video_speed_now({ speed: '1×' }) })
    const player = document.querySelector('video')
    if (!player) throw new Error('no video')
    player.currentTime = 30
    return { ...app, button, player }
  }
  const note = () => screen.getAllByRole('status').map((status) => status.textContent)

  it('jumps back and forth with Shift and the arrows, also while the video has the focus', async () => {
    const { router, user, player } = await playable()

    await user.keyboard('{Shift>}{ArrowRight}{ArrowRight}{/Shift}')
    expect(player.currentTime).toBe(50)
    expect(note()).toContain(m.video_forward({ seconds: 10 }))
    player.focus()
    const own = vi.fn()
    player.addEventListener('keydown', own)
    await user.keyboard('{Shift>}{ArrowLeft}{/Shift}')
    expect(own, 'the controls of the browser').not.toHaveBeenCalledWith(expect.objectContaining({ key: 'ArrowLeft' }))
    expect(player.currentTime).toBe(40)
    expect(router.state.location.pathname).toBe('/photos/v')
    await waitFor(() => expect(note()).not.toContain(m.video_back({ seconds: 10 })))
  })

  it('plays and pauses with Space, unless a button has the focus', async () => {
    const { user, button, player } = await playable()
    await user.keyboard(' ')
    expect(player.play).toHaveBeenCalledTimes(1)
    vi.spyOn(player, 'paused', 'get').mockReturnValue(false)
    await user.keyboard(' ')
    expect(player.pause).toHaveBeenCalledTimes(1)

    button.focus()
    await user.keyboard(' ')
    expect(await screen.findByRole('menu')).toBeTruthy()
    expect(player.pause).toHaveBeenCalledTimes(1)
  })

  it('changes its speed by keys and menus, says it, and forgets it with the next video', async () => {
    const { router, user, button, player } = await playable()
    await user.keyboard('>')
    expect(player.playbackRate).toBe(1.25)
    // The browser says so on its own.
    fireEvent(player, new Event('ratechange'))
    expect(button.getAttribute('aria-label')).toBe(m.video_speed_now({ speed: '1.25×' }))
    await user.keyboard('><<')
    fireEvent(player, new Event('ratechange'))
    expect(player.playbackRate).toBe(1)

    await user.click(button)
    expect(
      (await screen.findByRole('menuitemradio', { name: '1×' })).getAttribute('aria-checked'),
      'the speed it has',
    ).toBe('true')
    await user.click(screen.getByRole('menuitemradio', { name: '0.5×' }))
    expect(player.playbackRate).toBe(0.5)
    expect(player.defaultPlaybackRate).toBe(0.5)

    await user.click(screen.getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.video_playback() }))
    expect(await screen.findByRole('menuitem', { name: m.video_back({ seconds: 10 }) })).toBeTruthy()
    await user.keyboard('{Escape}{Escape}')

    await act(() => router.navigate({ to: '/photos/$assetId', params: { assetId: 'l' } }))
    await waitFor(() => expect(screen.queryByRole('button', { name: /×$/ })).toBeNull())
    await act(() => router.navigate({ to: '/photos/$assetId', params: { assetId: 'v' } }))
    expect(await screen.findByRole('button', { name: m.video_speed_now({ speed: '1×' }) })).toBeTruthy()
  })

  it('jumps on a double tap at its sides, once even where the browser does it as well', async () => {
    withWindowLayout()
    const { player } = await playable()
    const stage = document.querySelector('[data-viewer-stage]')
    if (!stage) throw new Error('no stage')
    vi.mocked(Element.prototype.getBoundingClientRect).mockReturnValue(DOMRect.fromRect({ width: 900, height: 800 }))
    const tap = (x: number) => {
      const at = { pointerId: 1, pointerType: 'touch', isPrimary: true, clientX: x, clientY: 300 }
      fireEvent.pointerDown(stage, at)
      fireEvent.pointerUp(stage, at)
    }

    tap(800)
    tap(800)
    player.currentTime += 10
    await waitFor(() => expect(note()).toContain(m.video_forward({ seconds: 10 })))
    await new Promise((resolve) => setTimeout(resolve, 400))
    expect(player.currentTime).toBe(40)

    tap(450)
    tap(450)
    await new Promise((resolve) => setTimeout(resolve, 400))
    expect(player.currentTime, 'the middle only shows and hides the controls').toBe(40)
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
    await user.keyboard('?')
    expect(
      await screen.findByRole('dialog', { name: m.shortcuts_title() }),
      'its other keys are the viewer’s',
    ).toBeTruthy()
    await user.keyboard('{Escape}')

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
    await user.keyboard('z')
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
