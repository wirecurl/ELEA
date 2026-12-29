import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { IDLE_MS } from '@/components/viewer/controls'
import type { AssetEdit } from '@/lib/api/schema.gen'
import { formatCoordinates, formatPlace, formatWallClock } from '@/lib/format'
import { readsHeic } from '@/lib/heic'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandsIn, empty, json, mockApi } from '@/test/api'
import { me, renderApp, serverApi, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { withWindowLayout } from '@/test/layout'
import { bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'
import { withMotionTokens } from '@/test/tokens'

vi.mock('@/lib/heic')

let restoreWidth: () => void
let restoreTokens: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  restoreTokens = withMotionTokens()
})

afterEach(() => {
  restoreWidth()
  restoreTokens()
  vi.unstubAllGlobals()
})

const june = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]
const may = [entry('c', '2024-05', 31, { libraryId: shared.id })]

/** Asset c, a JPEG with its RAW, in the shared library. */
const rawPair = detail(may[0] ?? entry('c', '2024-05'), {
  contributor: { id: 'ben', name: 'Ben' },
  camera: { make: 'FUJIFILM', model: 'X-T5', lens: 'XF16-55mmF2.8 R LM WR' },
  location: { latitude: 47.5596, longitude: 7.5886, altitude: null },
  place: { id: 2_661_604, city: 'Basel', region: 'Basel-City', countryCode: 'CH', latitude: 47.558, longitude: 7.573 },
  caption: 'Lake',
  resources: [
    ...detail(entry('c', '2024-05')).resources,
    {
      id: 'c-raw',
      role: 'alternatePhoto',
      sha256: 'b'.repeat(64),
      size: 28_000_000,
      originalFilename: 'DSCF0001.RAF',
      mimeType: 'image/x-fujifilm-raf',
      width: 7728,
      height: 5152,
      durationMs: null,
      cameraRaw: true,
      createdAt: '2026-01-01T00:00:00Z',
    },
  ],
})

function viewerApi(overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    ...shellApi(),
    ...serverApi,
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 2), bucket('2024-05', 1)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, june),
    'GET /api/timeline?scope=all&month=2024-05&offset=0&limit=2000': () => json(200, may),
    'GET /api/assets/a': () => json(200, detail(june[0] ?? entry('a', '2024-06'))),
    'GET /api/assets/b': () => json(200, detail(june[1] ?? entry('b', '2024-06'))),
    'GET /api/assets/c': () => json(200, rawPair),
    ...overrides,
  })
}

const dialog = () => screen.findByRole('dialog')

describe('viewer', () => {
  it('shows a deep-linked asset with its preview', async () => {
    viewerApi()
    renderApp('/photos/b')

    const viewer = await dialog()
    await waitFor(() =>
      expect(viewer.getAttribute('aria-label')).toBe(
        m.viewer_title_dated({ kind: m.tile_photo(), date: formatWallClock('2024-06-10T12:00:00.000000000') }),
      ),
    )
    const sources = (selector: string) =>
      [...viewer.querySelectorAll(selector)].map((image) => image.getAttribute('src'))
    expect(sources('[data-viewer-stage] > div > div img')).toEqual(['/api/assets/b/thumbnail', '/api/assets/b/preview'])
    // Its neighbours wait beside it to slide in.
    await waitFor(() =>
      expect(sources('[data-viewer-stage] > div > img')).toEqual(['/api/assets/a/preview', '/api/assets/c/preview']),
    )
  })

  it('asks for a picture again when it has changed, and for no other', async () => {
    const [first = entry('a', '2024-06'), second = entry('b', '2024-06')] = june
    let thumbhash = 'AAAA'
    viewerApi({
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () =>
        json(200, [
          { ...first, thumbhash: 'CCCC' },
          { ...second, thumbhash },
        ]),
    })
    renderApp('/photos/b')
    const viewer = await dialog()
    const previews = () =>
      [...viewer.querySelectorAll('img[src*="/preview"]')].map((image) => image.getAttribute('src'))
    await waitFor(() =>
      expect(previews()).toEqual([
        '/api/assets/a/preview?v=CCCC',
        '/api/assets/b/preview?v=AAAA',
        '/api/assets/c/preview',
      ]),
    )

    act(() => FakeEventSource.opened[0]?.change(1))
    thumbhash = 'BB+B'
    act(() => FakeEventSource.opened[0]?.change(2))

    await waitFor(() => expect(previews()).toContain('/api/assets/b/preview?v=BB%2BB'))
    expect(previews()).toContain('/api/assets/a/preview?v=CCCC')
  })

  it('decodes the neighbours ahead, so they slide in without a blank frame', async () => {
    const decode = vi.spyOn(HTMLImageElement.prototype, 'decode').mockResolvedValue(undefined)
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    const neighbour = await waitFor(() => {
      const found = viewer.querySelector('[data-viewer-stage] > div > img')
      if (!(found instanceof HTMLImageElement)) throw new Error('no neighbour yet')
      return found
    })

    fireEvent.load(neighbour)
    expect(decode.mock.contexts).toContain(neighbour)
  })

  it('moves to the neighbours with the arrow keys and buttons, across months', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    await dialog()
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )

    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(true),
    )
    // On a touch screen the buttons give way to swipes, yet a screen reader still finds them.
    expect(screen.getByRole('button', { name: m.viewer_previous() }).parentElement?.className).toMatch(
      /pointer-coarse:not-focus-within:sr-only/,
    )
    expect(screen.getByRole('button', { name: m.viewer_previous() }).parentElement?.className).not.toMatch(
      /pointer-coarse:hidden/,
    )
    // At an end, the button towards it leaves the photo alone.
    expect(screen.getByRole('button', { name: m.viewer_next() }).className).toMatch(/disabled:opacity-0/)
    await user.click(screen.getByRole('button', { name: m.viewer_previous() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/a'))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_previous() }).hasAttribute('disabled')).toBe(true),
    )
  })

  it('shows when, where and with what an asset was taken, and its files, with i', async () => {
    viewerApi()
    const { user } = renderApp('/photos/c')
    await dialog()
    await waitFor(() => expect(screen.getByRole('button', { name: m.menu_more() })).toBeTruthy())

    await user.keyboard('i')
    const info = await screen.findByRole('complementary', { name: m.viewer_info() })

    expect(within(info).getByText(formatWallClock('2024-05-31T12:00:00.000000000'))).toBeTruthy()
    expect(within(info).getByText(`UTC+02:00 · ${m.capture_source_offset()}`)).toBeTruthy()
    expect(within(info).getByText('FUJIFILM X-T5')).toBeTruthy()
    expect(within(info).getByText('XF16-55mmF2.8 R LM WR')).toBeTruthy()
    expect(within(info).getByText(formatCoordinates(47.5596, 7.5886))).toBeTruthy()
    expect(within(info).getByText(formatPlace({ city: 'Basel', region: 'Basel-City', countryCode: 'CH' }))).toBeTruthy()
    expect(within(info).getByText('Family')).toBeTruthy()
    expect(within(info).getByText(m.info_contributor({ name: 'Ben' }))).toBeTruthy()
    expect(within(info).getByText('Lake')).toBeTruthy()
    const raw = within(info).getByRole('link', { name: m.info_download_file({ name: 'DSCF0001.RAF' }) })
    expect(raw.getAttribute('href')).toBe('/api/assets/c/resources/c-raw/original')
    expect(raw.hasAttribute('download')).toBe(true)
    expect(within(info).getByText(m.role_alternate_photo(), { exact: false })).toBeTruthy()

    await user.keyboard('i')
    await waitFor(() => expect(screen.queryByRole('complementary', { name: m.viewer_info() })).toBeNull())
  })

  describe('the info', () => {
    afterEach(() => vi.restoreAllMocks())

    const slides = (layer: HTMLElement | null) =>
      (layer?.getAnimations() ?? []).map((animation) => {
        const effect = animation.effect
        const frames = effect instanceof KeyframeEffect ? effect.getKeyframes() : []
        return {
          frames: frames.map(({ opacity, transform }) => ({ opacity, transform })),
          duration: effect?.getTiming().duration,
        }
      })
    const away = (transform: string) => ({ opacity: '0', transform })
    const there = { opacity: '1', transform: 'none' }

    it('comes up from the foot on phones and goes down again once it has left', async () => {
      viewerApi()
      const { user } = renderApp('/photos/c')
      const viewer = await dialog()

      await user.keyboard('i')
      const layer = (await screen.findByRole('complementary', { name: m.viewer_info() })).parentElement
      expect(slides(layer)).toEqual([{ frames: [away('translateY(2rem)'), there], duration: 200 }])
      expect(viewer.getAttribute('data-panel')).toBe('open')

      await user.keyboard('i')
      expect(viewer.hasAttribute('data-panel')).toBe(false)
      expect(slides(layer).at(-1)).toEqual({ frames: [there, away('translateY(2rem)')], duration: 200 })
      expect(layer?.isConnected).toBe(true)
      await waitFor(() => expect(layer?.isConnected).toBe(false))
    })

    it('floats in from the side over the photo on wider screens', async () => {
      viewerApi()
      const { user } = renderApp('/photos/c')
      await dialog()
      await user.keyboard('i')
      const layer = (await screen.findByRole('complementary', { name: m.viewer_info() })).parentElement
      // Where the stylesheet sets it from md up; happy-dom applies none.
      layer?.style.setProperty('position', 'absolute')

      await user.keyboard('i')
      expect(slides(layer).at(-1)).toEqual({ frames: [there, away('translateX(2rem)')], duration: 200 })
    })

    it('comes and goes at once for those who asked for less motion', async () => {
      vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({
        matches: query === '(prefers-reduced-motion: reduce)',
        media: query,
        onchange: null,
        addListener: () => undefined,
        removeListener: () => undefined,
        addEventListener: () => undefined,
        removeEventListener: () => undefined,
        dispatchEvent: () => false,
      }))
      viewerApi()
      const { user } = renderApp('/photos/c')
      await dialog()

      await user.keyboard('i')
      const layer = (await screen.findByRole('complementary', { name: m.viewer_info() })).parentElement
      expect(slides(layer).map(({ duration }) => duration)).toEqual([0])
      await user.keyboard('i')
      await waitFor(() => expect(layer?.isConnected).toBe(false))
    })
  })

  it('closes with Escape to the timeline', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    await dialog()

    await user.keyboard('{Escape}')

    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('goes back to where the timeline was when opened from it', async () => {
    viewerApi()
    const { router, user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())

    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    await dialog()
    await user.click(screen.getByRole('button', { name: m.ui_close() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(router.state.location.state.__TSR_index).toBe(0)
    await waitFor(() => expect(document.activeElement?.getAttribute('data-asset-id')).toBe('b'))
  })

  it('says so when the asset is not visible', async () => {
    viewerApi({ 'GET /api/assets/gone': () => apiError(404, 'asset_not_found') })
    renderApp('/photos/gone')

    const viewer = await dialog()
    expect(await within(viewer).findByText(m.error_asset_not_found())).toBeTruthy()
    expect(within(viewer).getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(true)
  })
})

describe('opening and closing', () => {
  /**
   * A screen of 1000 by 800 pixels with the tile of b at `tileX`, 200, and the stage `stageWidth` wide beside a
   * panel, as happy-dom lays nothing out.
   */
  function withScreen({ tileX = 100, stageWidth = 1000 } = {}) {
    vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(800)
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this.matches('[data-asset-id="b"]')) return DOMRect.fromRect({ x: tileX, y: 200, width: 200, height: 200 })
      if (this.matches('[data-viewer-stage]')) return DOMRect.fromRect({ x: 0, y: 0, width: stageWidth, height: 800 })
      return DOMRect.fromRect({ x: 0, y: 0, width: 1000, height: 800 })
    })
  }
  const frameOf = (viewer: HTMLElement) => viewer.querySelector<HTMLElement>('[data-viewer-stage] > div > div')
  const firstFrame = (element: HTMLElement | null) => {
    const effect = element?.getAnimations()[0]?.effect
    return effect instanceof KeyframeEffect ? effect.getKeyframes()[0] : undefined
  }

  afterEach(() => vi.restoreAllMocks())

  it('grows the photo out of its tile and shrinks it back into it', async () => {
    viewerApi()
    const { router, user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())
    withScreen()
    const tile = document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body

    await user.click(tile)
    const viewer = await dialog()
    expect(firstFrame(frameOf(viewer))?.transform).toMatch(/^translate\(/)
    expect(tile.style.visibility).toBe('hidden')
    await waitFor(() => expect(tile.style.visibility).toBe(''))

    await user.click(screen.getByRole('button', { name: m.ui_close() }))
    await waitFor(() => expect(tile.style.visibility).toBe('hidden'))
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(tile.style.visibility).toBe('')
  })

  it('grows the photo into the stage as measured, not the window', async () => {
    viewerApi()
    const { user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())
    withScreen({ stageWidth: 600 })

    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    const frame = frameOf(await dialog())
    expect(frame?.style.width).toBe('600px')
    expect(frame?.style.top).toBe('200px')
    expect(firstFrame(frame)?.transform).toMatch(/^translate\(/)
  })

  it('shows the tile it grew out of again, also when stepping on while it grows', async () => {
    viewerApi()
    const { router, user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())
    withScreen()
    const tile = document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body

    await user.click(tile)
    const viewer = await dialog()
    expect(tile.style.visibility).toBe('hidden')
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/a'))
    await waitFor(() => expect(tile.style.visibility).toBe(''))
    expect(frameOf(viewer)?.hasAttribute('data-morphing')).toBe(false)
  })

  it('leaves the grid where it brought the tile into view as it goes back to it', async () => {
    viewerApi()
    const { router, user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())
    withScreen()
    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    await dialog()
    // Scrolled on from the tile, as the viewer stepped through the grid; closing brings the tile back into view.
    window.scrollTo({ top: 2000 })
    let kept = 0
    const back = router.history.back.bind(router.history)
    vi.spyOn(router.history, 'back').mockImplementation(() => {
      kept = window.scrollY
      back()
    })

    await user.click(screen.getByRole('button', { name: m.ui_close() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(kept).toBeGreaterThan(0)
    expect(window.scrollY).toBe(kept)
    // The browser puts the page back where it was when the viewer opened.
    act(() => {
      window.scrollTo({ top: 0 })
      window.dispatchEvent(new Event('scroll'))
    })
    expect(window.scrollY).toBe(kept)
  })

  it('takes its timing from the design tokens', async () => {
    document.documentElement.style.setProperty('--duration-open', '.5s')
    viewerApi()
    const { user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())
    withScreen()

    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    const viewer = await dialog()
    expect(frameOf(viewer)?.getAnimations()[0]?.effect?.getTiming().duration).toBeCloseTo(500)
  })

  it('fades in without a tile to grow out of', async () => {
    viewerApi()
    renderApp('/photos/b')
    withScreen()
    const viewer = await dialog()
    expect(firstFrame(frameOf(viewer))).toMatchObject({ opacity: '0' })
  })

  it('fades the info out with the controls as it shrinks the photo into its tile', async () => {
    viewerApi()
    const { router, user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())
    withScreen({ stageWidth: 680 })
    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    const viewer = await dialog()
    await user.keyboard('i')
    const info = await within(viewer).findByRole('complementary', { name: m.viewer_info() })

    await user.click(within(viewer).getAllByRole('button', { name: m.ui_close() })[0] ?? viewer)
    const leaving = (layer: Element | null) => {
      const effect = layer?.getAnimations().at(-1)?.effect
      return effect instanceof KeyframeEffect ? { frames: effect.getKeyframes(), timing: effect.getTiming() } : {}
    }
    await waitFor(() => expect(leaving(info.parentElement).frames).toMatchObject([{ opacity: '0' }]))
    expect(leaving(info.parentElement).timing).toEqual(
      leaving(viewer.querySelector('[data-viewer-control]')?.parentElement ?? null).timing,
    )
    expect(firstFrame(frameOf(viewer))?.transform).toMatch(/^translate\(/)
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
  })

  it('fades out instead when the info hides the tile', async () => {
    viewerApi()
    const { router, user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())
    withScreen({ tileX: 750, stageWidth: 680 })
    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    const viewer = await dialog()
    await user.keyboard('i')
    await within(viewer).findByRole('complementary', { name: m.viewer_info() })

    await user.click(within(viewer).getAllByRole('button', { name: m.ui_close() })[0] ?? viewer)
    await waitFor(() => expect(firstFrame(frameOf(viewer))).toMatchObject({ opacity: '0' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
  })

  it('neither grows nor fades for those who asked for less motion', async () => {
    vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({
      matches: query === '(prefers-reduced-motion: reduce)',
      media: query,
      onchange: null,
      addListener: () => undefined,
      removeListener: () => undefined,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
      dispatchEvent: () => false,
    }))
    viewerApi()
    const { router, user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())
    withScreen()

    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    const viewer = await dialog()
    expect(frameOf(viewer)?.getAnimations()).toEqual([])
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
  })
})

describe('the controls over the photo', () => {
  const controls = (viewer: HTMLElement) => viewer.getAttribute('data-controls')

  it('hide once the pointer rests and come back when it moves or a key is pressed', async () => {
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    vi.useFakeTimers()
    try {
      fireEvent.pointerMove(viewer, { pointerType: 'mouse' })
      expect(controls(viewer)).toBe('shown')
      act(() => {
        vi.advanceTimersByTime(IDLE_MS)
      })
      expect(controls(viewer)).toBe('hidden')

      fireEvent.pointerMove(viewer, { pointerType: 'mouse' })
      expect(controls(viewer)).toBe('shown')
      act(() => {
        vi.advanceTimersByTime(IDLE_MS)
      })
      fireEvent.keyDown(viewer, { key: 'Shift' })
      expect(controls(viewer)).toBe('shown')
    } finally {
      vi.useRealTimers()
    }
  })

  afterEach(() => vi.restoreAllMocks())

  /**
   * Lets the test say which control the pointer is over and which has the focus from the keyboard, as the
   * attributes `data-hovered` and `data-keyboard` do; happy-dom tells neither apart.
   */
  const withPointerAndKeyboard = () => {
    const pseudo = (selector: string) =>
      selector.replaceAll(':hover', '[data-hovered]').replaceAll(':focus-visible', ':focus[data-keyboard]')
    const { matches, querySelector } = Element.prototype
    vi.spyOn(Element.prototype, 'matches').mockImplementation(function (this: Element, selector: string) {
      return matches.call(this, pseudo(selector))
    })
    vi.spyOn(Element.prototype, 'querySelector').mockImplementation(function (this: Element, selector: string) {
      return querySelector.call(this, pseudo(selector))
    })
  }
  const rest = () =>
    act(() => {
      vi.advanceTimersByTime(IDLE_MS)
    })

  it('stay while the keyboard is in them, but not for a button the pointer pressed', async () => {
    withPointerAndKeyboard()
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    const close = screen.getByRole('button', { name: m.ui_close() })
    const info = screen.getByRole('button', { name: m.viewer_info() })
    vi.useFakeTimers()
    try {
      close.setAttribute('data-keyboard', '')
      act(() => close.focus())
      rest()
      rest()
      expect(controls(viewer)).toBe('shown')
      act(() => viewer.focus())
      rest()
      expect(controls(viewer)).toBe('hidden')

      act(() => info.focus())
      expect(controls(viewer)).toBe('hidden')
      fireEvent.pointerMove(viewer, { pointerType: 'mouse' })
      rest()
      expect(controls(viewer)).toBe('hidden')
    } finally {
      vi.useRealTimers()
    }
  })

  it('stay while the pointer is over them', async () => {
    withPointerAndKeyboard()
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    const control = screen.getByRole('button', { name: m.ui_close() }).closest('[data-viewer-control]')
    vi.useFakeTimers()
    try {
      control?.setAttribute('data-hovered', '')
      fireEvent.pointerMove(viewer, { pointerType: 'mouse' })
      rest()
      expect(controls(viewer)).toBe('shown')
      control?.removeAttribute('data-hovered')
      rest()
      expect(controls(viewer)).toBe('hidden')
    } finally {
      vi.useRealTimers()
    }
  })

  it('stay while a menu of theirs is open', async () => {
    viewerApi()
    const { user } = renderApp('/photos/b')
    const viewer = await dialog()
    const more = await screen.findByRole('button', { name: m.menu_more() })
    await user.click(more)
    await waitFor(() => expect(more.getAttribute('aria-expanded')).toBe('true'))
    vi.useFakeTimers()
    try {
      fireEvent.pointerMove(viewer, { pointerType: 'mouse' })
      rest()
      expect(controls(viewer)).toBe('shown')
    } finally {
      vi.useRealTimers()
    }
  })

  it('toggle with a tap on the photo', async () => {
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    const photo = viewer.querySelector('img')?.closest('[data-viewer-stage]') ?? viewer
    const tap = () => {
      fireEvent.pointerDown(photo, { pointerType: 'touch', isPrimary: true, clientX: 300, clientY: 300 })
      fireEvent.pointerUp(photo, { pointerType: 'touch', isPrimary: true, clientX: 302, clientY: 301 })
    }

    tap()
    await waitFor(() => expect(controls(viewer)).toBe('hidden'))
    tap()
    await waitFor(() => expect(controls(viewer)).toBe('shown'))
  })
})

describe('swiping', () => {
  beforeEach(() => withWindowLayout())
  afterEach(() => vi.restoreAllMocks())

  const stageOf = (viewer: HTMLElement) => viewer.querySelector<HTMLElement>('[data-viewer-stage]') ?? viewer
  const trackOf = (viewer: HTMLElement) => viewer.querySelector<HTMLElement>('[data-viewer-stage] > div') ?? viewer
  /** A finger moving from `from` to `to` in a few steps. */
  const swipe = (element: HTMLElement, from: [number, number], to: [number, number]) => {
    const touch = { pointerType: 'touch', isPrimary: true, pointerId: 1 }
    fireEvent.pointerDown(element, { ...touch, clientX: from[0], clientY: from[1] })
    for (const share of [0.25, 0.5, 0.75, 1])
      fireEvent.pointerMove(element, {
        ...touch,
        clientX: from[0] + (to[0] - from[0]) * share,
        clientY: from[1] + (to[1] - from[1]) * share,
      })
    fireEvent.pointerUp(element, { ...touch, clientX: to[0], clientY: to[1] })
  }
  const ready = async () => {
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )
  }

  it('moves to the next asset across and back', async () => {
    viewerApi()
    const { router } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready()

    swipe(stageOf(viewer), [700, 400], [300, 420])
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    swipe(stageOf(viewer), [300, 400], [700, 380])
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
  })

  it('springs back from a swipe too short to move on', async () => {
    viewerApi()
    const { router } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready()

    swipe(stageOf(viewer), [500, 400], [480, 400])
    expect(trackOf(viewer).style.transform).toBe('')
    const effect = trackOf(viewer).getAnimations()[0]?.effect
    const frames = effect instanceof KeyframeEffect ? effect.getKeyframes() : []
    expect(frames.map((frame) => frame.transform)).toEqual(['translateX(-20px)', 'none'])
    await waitFor(() => expect(stageOf(viewer).hasAttribute('data-sliding')).toBe(false))
    expect(router.state.location.pathname).toBe('/photos/b')
  })

  it('holds the photo back towards a side without a neighbour', async () => {
    viewerApi()
    const { router } = renderApp('/photos/c')
    const viewer = await dialog()
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_previous() }).hasAttribute('disabled')).toBe(false),
    )
    const stage = stageOf(viewer)
    const touch = { pointerType: 'touch', isPrimary: true, pointerId: 1 }
    fireEvent.pointerDown(stage, { ...touch, clientX: 700, clientY: 400 })
    fireEvent.pointerMove(stage, { ...touch, clientX: 300, clientY: 400 })
    expect(trackOf(viewer).style.transform).toBe('translateX(-120px)')
    fireEvent.pointerUp(stage, { ...touch, clientX: 300, clientY: 400 })
    expect(router.state.location.pathname).toBe('/photos/c')
  })

  it('closes with a swipe down', async () => {
    viewerApi()
    const { router } = renderApp('/photos/b')
    const viewer = await dialog()

    swipe(stageOf(viewer), [500, 300], [520, 600])
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
  })

  it('swipes over a video, but leaves its control bar to it', async () => {
    viewerApi()
    const { router } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready()
    const video = document.createElement('video')
    video.controls = true
    video.getBoundingClientRect = () => DOMRect.fromRect({ x: 0, y: 0, width: 1000, height: 800 })
    stageOf(viewer).append(video)

    swipe(video, [700, 780], [300, 780])
    expect(router.state.location.pathname).toBe('/photos/b')
    swipe(video, [700, 400], [300, 400])
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
  })

  it('slides the neighbour in when stepping with a key', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready()

    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    const effect = trackOf(viewer).getAnimations()[0]?.effect
    const frames = effect instanceof KeyframeEffect ? effect.getKeyframes() : []
    expect(frames.map((frame) => frame.transform)).toEqual(['translateX(1032px)', 'none'])
  })

  /** Puts the track 400 px across, as half way through a slide. */
  const halfWay = (track: HTMLElement) =>
    vi.mocked(Element.prototype.getBoundingClientRect).mockImplementation(function (this: Element) {
      return DOMRect.fromRect({ x: this === track ? 400 : 0, width: 1000, height: 800 })
    })

  it('takes the photo where a slide under way has it, as a finger catches it', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready()
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    const track = trackOf(viewer)
    halfWay(track)

    const touch = { pointerType: 'touch', isPrimary: true, pointerId: 1 }
    fireEvent.pointerDown(stageOf(viewer), { ...touch, clientX: 500, clientY: 400 })
    expect(track.getAnimations()).toEqual([])
    expect(track.style.transform).toBe('translateX(400px)')
    fireEvent.pointerMove(stageOf(viewer), { ...touch, clientX: 600, clientY: 400 })
    expect(track.style.transform).toBe('translateX(500px)')
  })

  it('lets a slide caught by a tap go on to its end', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready()
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    const track = trackOf(viewer)
    halfWay(track)

    const touch = { pointerType: 'touch', isPrimary: true, pointerId: 1, clientX: 500, clientY: 400 }
    fireEvent.pointerDown(stageOf(viewer), touch)
    fireEvent.pointerUp(stageOf(viewer), touch)
    expect(track.style.transform).toBe('')
    const effect = track.getAnimations()[0]?.effect
    const frames = effect instanceof KeyframeEffect ? effect.getKeyframes() : []
    expect(frames.map((frame) => frame.transform)).toEqual(['translateX(400px)', 'none'])
  })
})

describe('the photo on the stage', () => {
  beforeEach(() => withWindowLayout())
  afterEach(() => vi.restoreAllMocks())

  const frameOf = (viewer: HTMLElement) => viewer.querySelector<HTMLElement>('[data-viewer-stage] > div > div')

  it('fits again once the stage changes size, as when the info opens under it', async () => {
    /** Resizes what an observer watches; happy-dom never does. */
    const observed = new Map<Element, (width: number, height: number) => void>()
    class Observer implements ResizeObserver {
      private readonly callback: ResizeObserverCallback
      constructor(callback: ResizeObserverCallback) {
        this.callback = callback
      }
      observe(target: Element) {
        observed.set(target, (width, height) => {
          const contentRect = DOMRect.fromRect({ width, height })
          this.callback(
            [{ target, contentRect, borderBoxSize: [], contentBoxSize: [], devicePixelContentBoxSize: [] }],
            this,
          )
        })
      }
      disconnect() {}
      unobserve() {}
    }
    vi.stubGlobal('ResizeObserver', Observer)
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    await waitFor(() => expect(frameOf(viewer)?.style.width).toBe('1000px'))
    const stage = viewer.querySelector('[data-viewer-stage]')
    const resize = stage && observed.get(stage)
    expect(resize).toBeDefined()

    act(() => resize?.(400, 300))
    expect(frameOf(viewer)?.style.width).toBe('400px')
    expect(Number.parseFloat(frameOf(viewer)?.style.top ?? '')).toBeCloseTo((300 - 400 / 1.5) / 2)
  })

  const unlisted = {
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [june[0]]),
    'GET /api/assets/b': () => json(200, detail(june[1] ?? entry('b', '2024-06'), { width: null, height: null })),
  }

  it('lays out a photo the grid does not list by its size once the asset has loaded', async () => {
    viewerApi({ 'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [june[0]]) })
    renderApp('/photos/b')
    const viewer = await dialog()
    await waitFor(() => expect(Number.parseFloat(frameOf(viewer)?.style.height ?? '')).toBeCloseTo(1000 / 1.5))
  })

  it('lays out a photo of unknown size by its image, also when it is loaded before the viewer listens', async () => {
    vi.spyOn(HTMLImageElement.prototype, 'complete', 'get').mockReturnValue(true)
    vi.spyOn(HTMLImageElement.prototype, 'naturalWidth', 'get').mockReturnValue(2000)
    vi.spyOn(HTMLImageElement.prototype, 'naturalHeight', 'get').mockReturnValue(1000)
    viewerApi(unlisted)
    renderApp('/photos/b')
    const viewer = await dialog()
    await waitFor(() => expect(frameOf(viewer)?.style.height).toBe('500px'))
  })

  it('lays out a photo of unknown size by its image once it has loaded', async () => {
    viewerApi(unlisted)
    renderApp('/photos/b')
    const viewer = await dialog()
    const image = await waitFor(() => {
      const found = viewer.querySelector('[data-viewer-stage] > div > div img')
      expect(found).toBeInstanceOf(HTMLImageElement)
      return found
    })
    expect(frameOf(viewer)?.style.width).toBe('')
    if (image) {
      Object.defineProperty(image, 'naturalWidth', { value: 2000 })
      Object.defineProperty(image, 'naturalHeight', { value: 1000 })
      fireEvent.load(image)
    }
    await waitFor(() => expect(frameOf(viewer)?.style.height).toBe('500px'))
  })
})

describe('zooming', () => {
  beforeEach(() => withWindowLayout())
  afterEach(() => vi.restoreAllMocks())

  const stageOf = (viewer: HTMLElement) => viewer.querySelector<HTMLElement>('[data-viewer-stage]') ?? viewer
  /** The zoom of the photo, as the layer that scales it says. */
  const zoomOf = (viewer: HTMLElement) =>
    viewer.querySelector<HTMLElement>('[data-viewer-stage] [style*="scale("]')?.style.transform
  const original = (viewer: HTMLElement) =>
    viewer.querySelector('img[src$="/original"], img[src*="/unedited?"]')?.getAttribute('src')
  const ready = async (viewer: HTMLElement) => {
    await waitFor(() => expect(within(viewer).getByRole('button', { name: m.menu_more() })).toBeTruthy())
  }

  it('zooms in and out at the centre with the keys', async () => {
    viewerApi()
    const { user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)

    await user.keyboard('+')
    // The 3:2 photo fits 1000 by 667 in the 1000 by 800 stage; twice its size, its middle stays.
    expect(zoomOf(viewer)).toBe('translate(-500px, -333.3333333333333px) scale(2)')
    expect(stageOf(viewer).hasAttribute('data-zoomed')).toBe(true)
    await user.keyboard('+')
    expect(zoomOf(viewer)).toMatch(/scale\(4\)$/)
    await user.keyboard('-')
    expect(zoomOf(viewer)).toMatch(/scale\(2\)$/)
    await user.keyboard('-')
    expect(zoomOf(viewer)).toBeUndefined()
    expect(stageOf(viewer).hasAttribute('data-zoomed')).toBe(false)
  })

  it('goes close up and back with Z, but not with another key held', async () => {
    viewerApi()
    const { user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)

    await user.keyboard('{Control>}z{/Control}{Meta>}z{/Meta}{Alt>}z{/Alt}{Shift>}Z{/Shift}')
    expect(zoomOf(viewer)).toBeUndefined()
    await user.keyboard('z')
    expect(zoomOf(viewer)).toMatch(/^translate\(-750px, -(500|499\.9+\d*)px\) scale\(2\.5\)$/)
    await user.keyboard('-+z')
    expect(zoomOf(viewer)).toBeUndefined()
  })

  it('goes close up at a double click and back with another', async () => {
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)

    fireEvent.doubleClick(stageOf(viewer), { clientX: 250, clientY: 400 })
    // The spot under the pointer stays: a quarter across, and the middle down.
    expect(zoomOf(viewer)).toMatch(/^translate\(-375px, -(500|499\.9+\d*)px\) scale\(2\.5\)$/)
    fireEvent.doubleClick(stageOf(viewer), { clientX: 250, clientY: 400 })
    expect(zoomOf(viewer)).toBeUndefined()
  })

  it('goes close up at a double tap, while a single tap shows or hides the controls', async () => {
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)
    const tap = () => {
      const touch = { pointerType: 'touch', isPrimary: true, pointerId: 3, clientX: 250, clientY: 400 }
      fireEvent.pointerDown(stageOf(viewer), touch)
      fireEvent.pointerUp(stageOf(viewer), touch)
    }

    tap()
    tap()
    expect(zoomOf(viewer)).toMatch(/scale\(2.5\)$/)
    expect(viewer.dataset.controls).toBe('shown')
    tap()
    await waitFor(() => expect(viewer.dataset.controls).toBe('hidden'))
    expect(zoomOf(viewer)).toMatch(/scale\(2.5\)$/)
  })

  it('zooms with the wheel at the pointer', async () => {
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)

    fireEvent.wheel(stageOf(viewer), { deltaY: -100, clientX: 500, clientY: 400 })
    expect(zoomOf(viewer)).toMatch(/scale\(1.22\d*\)$/)
    fireEvent.wheel(stageOf(viewer), { deltaY: 1000, clientX: 500, clientY: 400 })
    expect(zoomOf(viewer)).toBeUndefined()
  })

  it('listens to the wheel once, however often the viewer renders', async () => {
    const listen = vi.spyOn(HTMLElement.prototype, 'addEventListener')
    viewerApi()
    const { user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)
    const wheels = () =>
      listen.mock.calls.filter(([type], call) => type === 'wheel' && listen.mock.contexts[call] === stageOf(viewer))
        .length
    expect(wheels()).toBe(1)

    await user.keyboard('++-')
    fireEvent.wheel(stageOf(viewer), { deltaY: -100, clientX: 500, clientY: 400 })
    expect(wheels()).toBe(1)
  })

  it('pans a zoomed photo by dragging, within its edges, and does not swipe', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)
    await user.keyboard('+')
    const drag = (pointerType: string, dx: number) => {
      const pointer = { pointerType, isPrimary: true, pointerId: 4, button: 0 }
      fireEvent.pointerDown(stageOf(viewer), { ...pointer, clientX: 500, clientY: 400 })
      fireEvent.pointerMove(stageOf(viewer), { ...pointer, clientX: 500 + dx, clientY: 400 })
      fireEvent.pointerUp(stageOf(viewer), { ...pointer, clientX: 500 + dx, clientY: 400 })
    }

    drag('mouse', 100)
    expect(zoomOf(viewer)).toBe('translate(-400px, -333.3333333333333px) scale(2)')
    drag('touch', 900)
    expect(zoomOf(viewer)).toBe('translate(0px, -333.3333333333333px) scale(2)')
    expect(router.state.location.pathname).toBe('/photos/b')
  })

  it('pinches with two fingers', async () => {
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)
    const stage = stageOf(viewer)
    const finger = (pointerId: number) => ({ pointerType: 'touch', isPrimary: pointerId === 1, pointerId })

    fireEvent.pointerDown(stage, { ...finger(1), clientX: 400, clientY: 400 })
    fireEvent.pointerDown(stage, { ...finger(2), clientX: 600, clientY: 400 })
    fireEvent.pointerMove(stage, { ...finger(2), clientX: 800, clientY: 400 })
    expect(zoomOf(viewer)).toMatch(/scale\(2\)$/)
  })

  it('holds on to each finger, and forgets one the stage lost', async () => {
    const capture = vi.spyOn(Element.prototype, 'setPointerCapture').mockReturnValue(undefined)
    viewerApi()
    renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)
    const stage = stageOf(viewer)
    const finger = (pointerId: number) => ({ pointerType: 'touch', isPrimary: pointerId === 1, pointerId })

    fireEvent.pointerDown(stage, { ...finger(1), clientX: 400, clientY: 400 })
    expect(capture.mock.contexts).toEqual([stage])
    // What the finger went down on went away, and it was lifted elsewhere.
    fireEvent.lostPointerCapture(stage, finger(1))
    fireEvent.pointerDown(stage, { ...finger(2), clientX: 600, clientY: 400 })
    fireEvent.pointerMove(stage, { ...finger(2), clientX: 800, clientY: 400 })
    expect(zoomOf(viewer)).toBeUndefined()
  })

  it('leaves the click to a button on the stage', async () => {
    const capture = vi.spyOn(Element.prototype, 'setPointerCapture').mockReturnValue(undefined)
    viewerApi({ 'GET /api/assets/b': () => apiError(500, 'internal') })
    renderApp('/photos/b')
    const viewer = await dialog()
    const retry = await within(stageOf(viewer)).findByRole('button', { name: m.error_retry() })

    fireEvent.pointerDown(retry, { pointerType: 'mouse', button: 0, pointerId: 1 })
    expect(capture).not.toHaveBeenCalled()
  })

  it('starts each asset fitting', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)

    await user.keyboard('+')
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    expect(zoomOf(viewer)).toBeUndefined()
  })

  it('does not ease the zoom of one asset into the next', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)

    await user.keyboard('+')
    expect(viewer.querySelector('[data-viewer-zoom]')?.className).toMatch(/transition-transform/)
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    expect(viewer.querySelector('[data-viewer-zoom]')?.className).not.toMatch(/transition-transform/)
  })

  it('zooms back out as it closes, so the whole photo goes back into its tile', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)

    await user.keyboard('+')
    await user.click(within(viewer).getByRole('button', { name: m.ui_close() }))
    expect(zoomOf(viewer)).toBeUndefined()
    expect(viewer.querySelector('[data-viewer-zoom]')?.className).toMatch(/transition-transform/)
    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
  })

  it('loads the original once zoomed past the preview', async () => {
    viewerApi()
    const { user } = renderApp('/photos/b')
    const viewer = await dialog()
    await ready(viewer)

    // At twice its size, the photo is 2000 pixels wide, which the preview of 2048 still covers.
    await user.keyboard('+')
    expect(original(viewer)).toBeUndefined()
    await user.keyboard('+')
    expect(original(viewer)).toBe('/api/assets/b/resources/b-r/original')
    await user.keyboard('z')
    expect(original(viewer)).toBe('/api/assets/b/resources/b-r/original')
  })

  describe('of a photo not every browser reads', () => {
    const UNEDITED_PATH = 'GET /api/assets/b/unedited?v=b-r'
    const ofType = (mimeType: string, overrides: Parameters<typeof viewerApi>[0] = {}) => {
      const photo = detail(june[1] ?? entry('b', '2024-06'))
      const resources = photo.resources.map((resource) => ({ ...resource, mimeType }))
      return viewerApi({ 'GET /api/assets/b': () => json(200, { ...photo, resources }), ...overrides })
    }
    const zoomed = async () => {
      const { user } = renderApp('/photos/b')
      const viewer = await dialog()
      await ready(viewer)
      await user.keyboard('++')
      expect(zoomOf(viewer)).toMatch(/scale\(4\)$/)
      return viewer
    }

    it.each([
      ['image/heic', false],
      ['image/x-canon-cr3', true],
    ])('takes the JPEG the server makes of %s, once it is there', async (mimeType, readsHeicItself) => {
      vi.mocked(readsHeic).mockResolvedValue(readsHeicItself)
      let made = false
      const calls = ofType(mimeType, { [UNEDITED_PATH]: () => (made ? empty() : apiError(404, 'not_ready')) })
      const viewer = await zoomed()
      const asked = () => calls.filter(({ path }) => path.includes('/unedited')).length
      await waitFor(() => expect(asked()).toBe(1))
      expect(original(viewer)).toBeUndefined()
      made = true
      await waitFor(() => expect(original(viewer)).toBe('/api/assets/b/unedited?v=b-r'), { timeout: 3000 })
    })

    it('takes the file where the browser reads HEIC', async () => {
      vi.mocked(readsHeic).mockResolvedValue(true)
      const calls = ofType('image/heic')
      const viewer = await zoomed()
      await waitFor(() => expect(original(viewer)).toBe('/api/assets/b/resources/b-r/original'))
      expect(calls.filter(({ path }) => path.includes('/unedited'))).toEqual([])
    })

    it('stays at the preview when the server cannot make one', async () => {
      vi.mocked(readsHeic).mockResolvedValue(false)
      const calls = ofType('image/heic', { [UNEDITED_PATH]: () => apiError(404, 'rendition_unavailable') })
      const viewer = await zoomed()
      await waitFor(() => expect(calls.some(({ path }) => path.includes('/unedited'))).toBe(true))
      expect(original(viewer)).toBeUndefined()
    })

    it('asks for none before somebody comes close', async () => {
      vi.mocked(readsHeic).mockResolvedValue(false)
      const calls = ofType('image/heic')
      const { user } = renderApp('/photos/b')
      await ready(await dialog())
      await user.keyboard('+')
      await new Promise((resolve) => setTimeout(resolve, 400))
      expect(calls.filter(({ path }) => path.includes('/unedited'))).toEqual([])
    })
  })
})

describe('a stack in the viewer', () => {
  const burst = { id: 'stack-1', size: 3 }
  const members = [
    entry('s1', '2024-06', 10, { stack: burst }),
    entry('b', '2024-06', 10, { stack: burst }),
    entry('s3', '2024-06', 10, { stack: burst }),
  ]
  const stackApi = (overrides: Parameters<typeof mockApi>[0] = {}) =>
    viewerApi({
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () =>
        json(200, [june[0], { ...june[1], stack: burst }]),
      'GET /api/timeline/stacks/stack-1?scope=all': () =>
        json(200, { id: 'stack-1', keyAssetId: 'b', assets: members }),
      'GET /api/assets/b': () => json(200, detail(members[1] ?? entry('b', '2024-06'), { stackId: 'stack-1' })),
      'GET /api/assets/s1': () => json(200, detail(members[0] ?? entry('s1', '2024-06'), { stackId: 'stack-1' })),
      'GET /api/assets/s3': () => json(200, detail(members[2] ?? entry('s3', '2024-06'), { stackId: 'stack-1' })),
      ...overrides,
    })
  const strip = () => screen.findByRole('group', { name: m.viewer_stack({ count: 3, shown: '3' }) })
  const position = (index: number) => m.viewer_stack_position({ position: String(index), count: '3' })

  it('steps through its assets in a strip and leaves it with the arrow keys', async () => {
    stackApi()
    const { router, user } = renderApp('/photos/b')
    const assets = await strip()
    const key = within(assets).getByRole('button', { name: `${position(2)}, ${m.viewer_stack_key()}` })
    expect(key.getAttribute('aria-pressed')).toBe('true')

    await user.click(within(assets).getByRole('button', { name: position(3) }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/s3'))
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/s1'))
    expect(document.activeElement?.closest('[data-strip]')).toBeTruthy()

    ;(document.querySelector<HTMLElement>('[role="dialog"]') ?? document.body).focus()
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    expect(screen.queryByRole('group', { name: m.viewer_stack({ count: 3, shown: '3' }) })).toBeNull()
  })

  it('makes room for the versions of one while they are open', async () => {
    const edit: AssetEdit = { settings: { ...UNEDITED, mirrored: true }, state: 'ready', rendering: null }
    stackApi({
      'GET /api/assets/b': () => json(200, detail(entry('b', '2024-06'), { stackId: 'stack-1', edit })),
      'GET /api/assets/b/preview': () => empty(),
    })
    const { router, user } = renderApp('/photos/b')
    await strip()
    await screen.findByText(m.viewer_edited())
    await user.keyboard('{Shift>}V{/Shift}')
    expect(await screen.findByRole('group', { name: m.versions() })).toBeTruthy()
    expect(screen.queryByRole('group', { name: m.viewer_stack({ count: 3, shown: '3' }) })).toBeNull()

    await user.keyboard('{Escape}')
    await user.click(within(await strip()).getByRole('button', { name: position(3) }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/s3'))
  })

  it('makes the shown asset the key photo', async () => {
    const calls = stackApi({ 'POST /api/commands': applied })
    const { user } = renderApp('/photos/s3')
    await strip()
    expect(screen.queryByRole('button', { name: m.action_make_key_photo() })).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.action_make_key_photo() }))

    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'setStackKey', assetId: 's3' }]))
    expect(await screen.findByText(m.viewer_key_photo_set())).toBeTruthy()
  })

  it('makes a photo of the strip the key photo from its context menu', async () => {
    const calls = stackApi({ 'POST /api/commands': applied })
    const { user } = renderApp('/photos/b')
    const assets = within(await strip())

    await user.pointer({ keys: '[MouseRight]', target: assets.getByRole('button', { name: position(1) }) })
    await user.click(await screen.findByRole('menuitem', { name: m.action_make_key_photo() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'setStackKey', assetId: 's1' }]))
  })

  it('offers no key photo change on the key itself', async () => {
    stackApi()
    renderApp('/photos/b')
    await strip()
    expect(screen.queryByRole('button', { name: m.action_make_key_photo() })).toBeNull()
  })
})

describe('viewer actions', () => {
  const button = (name: string) => screen.findByRole('button', { name })
  const item = (name: string) => screen.findByRole('menuitem', { name })
  const openView = async (user: ReturnType<typeof renderApp>['user']) => {
    await user.click(await button(m.menu_more()))
    await user.click(await item(m.menu_view()))
    await item(m.shortcuts_title())
  }

  it('favourites the shown asset with f', async () => {
    const calls = viewerApi({ 'POST /api/commands': applied })
    const { user } = renderApp('/photos/b')
    await button(m.action_favourite())

    await user.keyboard('f')

    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'setFavourite', assetIds: ['b'], favourite: true }]))
  })

  it.each([
    ['the editor', 'e'],
    ['the question to trash', '{Delete}'],
    ['the keys', '?'],
    ['the capture time', 't'],
    ['the location', 'l'],
    ['the menu', '{Shift>}{F10}{/Shift}'],
  ])('gets the keys back itself from %s', async (_, key) => {
    viewerApi()
    const { user } = renderApp('/photos/a')
    const viewer = await dialog()
    await within(viewer).findByRole('button', { name: m.action_trash() })

    await user.keyboard(key)
    await waitFor(() => expect(viewer.contains(document.activeElement)).toBe(false))
    const over = document.activeElement?.closest('[role$="dialog"], [role="menu"]')
    expect(over).toBeTruthy()
    await user.keyboard('{Escape}')

    await waitFor(() => expect(over?.isConnected).toBe(false))
    await waitFor(() => expect(document.activeElement).toBe(viewer))
    expect(screen.queryByRole('tooltip')).toBeNull()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('gives the focus back to the button that opened a dialog', async () => {
    viewerApi()
    const { user } = renderApp('/photos/a')
    const trash = await within(await dialog()).findByRole('button', { name: m.action_trash() })

    act(() => trash.focus())
    await user.keyboard('{Enter}')
    await screen.findByRole('alertdialog')
    await user.keyboard('{Escape}')

    await waitFor(() => expect(document.activeElement).toBe(trash))
  })

  it('trashes with Delete after asking, then shows the next asset', async () => {
    const calls = viewerApi({ 'POST /api/commands': applied })
    const { router, user } = renderApp('/photos/b')
    await button(m.action_trash())
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )

    await user.keyboard('{Delete}')
    const confirm = await screen.findByRole('alertdialog')
    expect(commandsIn(calls)).toEqual([])
    await user.click(within(confirm).getByRole('button', { name: m.action_trash() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['b'] }])
    expect(screen.getByRole('dialog')).toBeTruthy()
  })

  it('leaves the keys in the question to trash to it, and trashes the asset asked about', async () => {
    const calls = viewerApi({ 'POST /api/commands': applied })
    const { router, user } = renderApp('/photos/b')
    await button(m.action_trash())
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )

    await user.keyboard('{Delete}')
    const confirm = await screen.findByRole('alertdialog')
    within(confirm).getByRole('button', { name: m.action_trash() }).focus()
    await user.keyboard('{ArrowRight}f+')
    expect(router.state.location.pathname).toBe('/photos/b')
    expect(commandsIn(calls)).toEqual([])
    expect(screen.getByRole('dialog', { hidden: true }).querySelector('[data-zoomed]')).toBeNull()

    await user.click(within(confirm).getByRole('button', { name: m.action_trash() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['b'] }]))
  })

  it('shows the asset before once the last one is archived', async () => {
    const calls = viewerApi({ 'POST /api/commands': applied })
    const { router, user } = renderApp('/photos/c')
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_previous() }).hasAttribute('disabled')).toBe(false),
    )

    await user.click(await button(m.menu_more()))
    await user.click(await item(m.action_archive()))

    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    expect(commandsIn(calls)).toEqual([{ type: 'setArchived', assetIds: ['c'], archived: true }])
  })

  it('stays on the asset when the server refuses to trash it', async () => {
    viewerApi({ 'POST /api/commands': () => apiError(409, 'asset_trashed') })
    const { router, user } = renderApp('/photos/b')
    await user.click(await button(m.action_trash()))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() }))

    expect(await screen.findByText(m.error_asset_trashed())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/photos/b')
  })

  it('adds a caption from the info panel with Control+Enter', async () => {
    let caption: string | null = null
    const calls = viewerApi({
      'GET /api/assets/b': () => json(200, detail(entry('b', '2024-06', 10), { caption })),
      'POST /api/commands': (call) => {
        caption = 'Sunset at the lake'
        return applied(call)
      },
    })
    const { user } = renderApp('/photos/b')
    await button(m.action_favourite())
    await user.keyboard('i')

    await user.click(await button(m.caption_add()))
    const field = screen.getByRole('textbox', { name: m.info_caption() })
    expect(document.activeElement).toBe(field)
    await user.type(field, '  Sunset at the lake ')
    expect(screen.getByText(m.caption_count({ length: '18', max: '2,000' }))).toBeTruthy()
    await user.keyboard('{Control>}{Enter}{/Control}')

    expect(await screen.findByText('Sunset at the lake')).toBeTruthy()
    expect(screen.queryByRole('textbox')).toBeNull()
    expect(commandsIn(calls)).toEqual([{ type: 'setCaption', assetId: 'b', caption: 'Sunset at the lake' }])
  })

  it('removes a caption saved empty', async () => {
    const calls = viewerApi({ 'POST /api/commands': applied })
    const { user } = renderApp('/photos/c')
    await button(m.action_favourite())
    await user.keyboard('i')

    await user.click(await button(m.caption_edit()))
    await user.clear(screen.getByRole('textbox', { name: m.info_caption() }))
    await user.click(screen.getByRole('button', { name: m.ui_save() }))

    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'setCaption', assetId: 'c', caption: null }]))
  })

  it('does not send a caption that is too long', async () => {
    const calls = viewerApi({ 'POST /api/commands': applied })
    const { user } = renderApp('/photos/b')
    await button(m.action_favourite())
    await user.keyboard('i')
    await user.click(await button(m.caption_add()))

    await user.paste('é'.repeat(2001))
    expect(screen.getByText(m.caption_too_long({ max: '2,000' }))).toBeTruthy()
    const save = screen.getByRole('button', { name: m.ui_save() })
    expect(save.hasAttribute('disabled')).toBe(true)
    await user.keyboard('{Control>}{Enter}{/Control}')

    expect(commandsIn(calls)).toEqual([])
    await user.keyboard('{Backspace}')
    expect(save.hasAttribute('disabled')).toBe(false)
  })

  it('leaves the caption with Escape but keeps the viewer open', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/c')
    await button(m.action_favourite())
    await user.keyboard('i')
    await user.click(await button(m.caption_edit()))

    await user.keyboard(' and hills{Escape}')

    expect(screen.queryByRole('textbox')).toBeNull()
    expect(screen.getByText('Lake')).toBeTruthy()
    expect(screen.getByRole('dialog')).toBeTruthy()
    expect(router.state.location.pathname).toBe('/photos/c')
  })

  it('keeps the caption being written when the server refuses it', async () => {
    viewerApi({ 'POST /api/commands': () => apiError(400, 'invalid_caption') })
    const { user } = renderApp('/photos/c')
    await button(m.action_favourite())
    await user.keyboard('i')
    await user.click(await button(m.caption_edit()))

    await user.keyboard(' and hills')
    await user.click(screen.getByRole('button', { name: m.ui_save() }))

    expect(await screen.findByText(m.error_invalid_caption())).toBeTruthy()
    expect(screen.getByRole<HTMLTextAreaElement>('textbox', { name: m.info_caption() }).value).toBe('Lake and hills')
  })

  it('switches a RAW pair between its RAW and its JPEG', async () => {
    let display: 'processed' | 'raw' = 'processed'
    const calls = viewerApi({
      'GET /api/assets/c': () => json(200, { ...rawPair, display }),
      'POST /api/commands': (call) => {
        display = 'raw'
        return applied(call)
      },
    })
    const { user } = renderApp('/photos/c')

    await openView(user)
    // The way of the mouse into a submenu needs a layout, which happy-dom has none of.
    fireEvent.click(await item(m.viewer_show_raw()))

    expect(await screen.findByText(m.viewer_showing_raw())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'setDisplay', assetIds: ['c'], display: 'raw' }])
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await openView(user)
    expect(await item(m.viewer_show_format({ format: 'JPEG' }))).toBeTruthy()
  })

  it('offers no RAW for a photo without one, and says so when the server has none', async () => {
    viewerApi({ 'POST /api/commands': () => apiError(409, 'no_raw') })
    const { router, user } = renderApp('/photos/b')
    await openView(user)
    expect(screen.queryByRole('menuitem', { name: m.viewer_show_raw() })).toBeNull()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.getAllByRole('menu')).toHaveLength(1))
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    expect(router.state.location.pathname).toBe('/photos/b')

    await router.navigate({ to: '/photos/$assetId', params: { assetId: 'c' } })
    await waitFor(() => expect(document.querySelector('[data-viewer-stage] img[src*="/assets/c/"]')).not.toBeNull())
    await openView(user)
    fireEvent.click(await item(m.viewer_show_raw()))

    expect(await screen.findByText(m.error_no_raw())).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await openView(user)
    expect(await item(m.viewer_show_raw())).toBeTruthy()
  })
})
