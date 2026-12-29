import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { IDLE_MS } from '@/components/viewer/controls'
import type { PublicAsset } from '@/lib/api/schema.gen'
import { PART_SIZE } from '@/lib/timeline/parts'
import { m } from '@/paraglide/messages'
import { albumOf, ownItem, sharedItem } from '@/test/albums'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, serverApi, shellApi } from '@/test/app'
import { person } from '@/test/people'
import { ben, bucket, detail, entry, personal, summary, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void
const play = vi.fn<HTMLMediaElement['play']>()
const pause = vi.fn<HTMLMediaElement['pause']>()

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  // Only what the slideshow waits for: the router and the queries go on by themselves.
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'], shouldAdvanceTime: true })
  play.mockReset().mockResolvedValue(undefined)
  pause.mockReset()
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockImplementation(play)
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(pause)
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  restoreWidth()
  localStorage.clear()
})

type Handlers = Parameters<typeof mockApi>[0]

const june = [entry('a', '2024-06', 20, { thumbhash: 'AAAA' }), entry('b', '2024-06', 10), entry('c', '2024-06', 5)]
const may = [entry('d', '2024-05', 20), entry('e', '2024-05', 10)]

const timelineApi = (months: Record<string, typeof june> = { '2024-06': june, '2024-05': may }, more: Handlers = {}) =>
  mockApi({
    ...shellApi(),
    ...serverApi,
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets': () =>
      json(
        200,
        Object.entries(months).map(([month, assets]) => bucket(month, assets.length)),
      ),
    'GET /api/timeline': ({ path }) => {
      const query = new URL(path, 'http://test').searchParams
      const offset = Number(query.get('offset'))
      return json(200, (months[query.get('month') ?? ''] ?? []).slice(offset, offset + Number(query.get('limit'))))
    },
    ...Object.fromEntries(
      Object.values(months)
        .flat()
        .map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))]),
    ),
    ...more,
  })

const tile = (id: string) =>
  waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject(new Error(id)))
const slideshow = () => screen.findByRole('dialog', { name: m.slideshow() })
const slide = (id: string) => document.querySelector<HTMLElement>(`[data-slide="${id}"]`)
const shown = () => document.querySelector<HTMLElement>('[data-role="shown"]')?.dataset.slide
const waiting = () =>
  [...document.querySelectorAll<HTMLElement>('[data-role="ahead"]')].map((element) => element.dataset.slide)

/** Loads the picture of a slide, or fails to. */
async function picture(id: string, event: 'load' | 'error' = 'load') {
  const image = await waitFor(() => slide(id)?.querySelector('img') ?? Promise.reject(new Error(id)))
  await act(async () => {
    fireEvent[event](image)
    await vi.advanceTimersByTimeAsync(0)
  })
}

async function pass(seconds: number) {
  await act(() => vi.advanceTimersByTimeAsync(seconds * 1000))
}

/** Opens the timeline and its slideshow at the tile `id`. */
async function start(id = 'a') {
  const app = renderApp('/')
  const from = await tile(id)
  act(() => from.focus())
  await app.user.keyboard('s')
  return { ...app, dialog: await slideshow() }
}

const button = (name: string) => screen.getByRole('button', { name })

describe('a slideshow', () => {
  it('shows one after the other for five seconds each, those to come loaded ahead', async () => {
    timelineApi()
    await start()
    expect(shown()).toBeUndefined()
    expect(waiting()).toEqual(['a', 'b', 'c'])
    expect(slide('a')?.querySelector('img')?.getAttribute('src')).toBe('/api/assets/a/preview?v=AAAA')
    await picture('a')
    expect(shown()).toBe('a')

    await picture('b')
    await pass(4.9)
    expect(shown()).toBe('a')
    await pass(0.2)
    expect(shown()).toBe('b')
    // The one before stays under it for the cross-fade.
    expect(slide('a')?.dataset.role).toBe('under')
    expect(slide('a')?.getAttribute('aria-hidden')).toBe('true')
  })

  it('waits for the next picture and leaves out what cannot be shown', async () => {
    timelineApi()
    await start()
    await picture('a')
    await pass(6)
    expect(shown()).toBe('a')
    await picture('b', 'error')
    expect(shown()).toBe('a')
    await picture('c')
    expect(shown()).toBe('c')
  })

  it('goes on into the next month and starts over at the end where it began', async () => {
    const calls = timelineApi()
    const { user } = await start('c')
    const months = () =>
      calls
        .filter(({ path }) => path.startsWith('/api/timeline?'))
        .map(({ path }) => new URL(path, 'http://test').searchParams.get('month'))
    for (const id of ['c', 'd', 'e']) {
      await picture(id)
      expect(shown()).toBe(id)
      await user.keyboard('{ArrowRight}')
    }
    await waitFor(() => expect(shown()).toBe('c'))
    expect(new Set(months())).toEqual(new Set(['2024-06', '2024-05']))
  })

  it('steps with the arrows, also back into the month before', async () => {
    timelineApi()
    const { user } = await start('d')
    await picture('d')
    await user.keyboard('{ArrowLeft}')
    await picture('c')
    expect(shown()).toBe('c')
    await user.keyboard('{ArrowRight}')
    expect(shown()).toBe('d')
  })

  it.each([
    { from: 2 * PART_SIZE - 1, key: '{ArrowRight}', to: 2 * PART_SIZE, what: 'on into the third' },
    { from: PART_SIZE, key: '{ArrowLeft}', to: PART_SIZE - 1, what: 'back into the first' },
  ])('goes from the second part of a large month $what', async ({ from, key, to }) => {
    const many = Array.from({ length: 2 * PART_SIZE + 2 }, (_, index) => entry(`p${index}`, '2024-06', 20))
    const calls = timelineApi(
      { '2024-06': many },
      {
        [`GET /api/timeline/positions/p${from}?scope=all`]: () => json(200, { month: '2024-06', index: from }),
      },
    )
    const { user } = renderApp(`/photos/p${from}`)
    await within(await screen.findByRole('dialog')).findByRole('button', { name: m.action_edit() })
    await user.keyboard('s')
    await slideshow()
    await picture(`p${from}`)
    await user.keyboard(key)
    await picture(`p${to}`)
    expect(shown()).toBe(`p${to}`)
    await user.keyboard(key === '{ArrowRight}' ? '{ArrowLeft}' : '{ArrowRight}')
    expect(shown()).toBe(`p${from}`)
    const offsets = calls.flatMap(({ path }) => /^\/api\/timeline\?.*offset=(\d+)/.exec(path)?.[1] ?? [])
    expect(offsets).toContain(String(Math.floor(to / PART_SIZE) * PART_SIZE))
  })

  it('pauses with the space bar, a click and its button, and with the page hidden', async () => {
    timelineApi()
    const { user, dialog } = await start()
    await picture('a')
    await picture('b')
    await user.click(button(m.slideshow_pause()))
    await user.keyboard('  ')
    expect(button(m.slideshow_play())).toBeTruthy()
    await pass(20)
    expect(shown()).toBe('a')

    await user.click(slide('a') ?? dialog)
    expect(button(m.slideshow_pause())).toBeTruthy()
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    fireEvent(document, new Event('visibilitychange'))
    await pass(20)
    expect(shown()).toBe('a')
    vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('visible')
    fireEvent(document, new Event('visibilitychange'))
    await pass(5.1)
    expect(shown()).toBe('b')
  })

  it('ends with Escape and brings the photo shown last into focus', async () => {
    timelineApi()
    const { user } = await start()
    await picture('a')
    await user.keyboard('{ArrowRight}')
    await picture('b')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    await waitFor(async () => expect(document.activeElement).toBe(await tile('b')))
  })

  it('has its time chosen, which stays for the next one', async () => {
    timelineApi()
    const { user } = await start()
    await picture('a')
    await picture('b')
    const time = screen.getByRole('combobox', { name: m.slideshow_time() })
    expect(time.textContent).toContain(m.slideshow_seconds({ shown: '5' }))
    await user.click(time)
    await user.click(await screen.findByRole('option', { name: m.slideshow_seconds({ shown: '10' }) }))
    await waitFor(() => expect(time.textContent).toContain(m.slideshow_seconds({ shown: '10' })))
    expect(localStorage.getItem('elea-slideshow-seconds')).toBe('10')
    // The keys are the slideshow's again.
    await waitFor(() => expect(screen.queryByRole('listbox')).toBeNull())
    await user.keyboard('  ')
    expect(screen.queryByRole('listbox')).toBeNull()
    await pass(6)
    expect(shown()).toBe('a')
    await pass(5)
    expect(shown()).toBe('b')
  })

  it('hides its controls while nothing happens and shows them again', async () => {
    timelineApi()
    const { user, dialog } = await start()
    await picture('a')
    const controls = () => dialog.querySelector<HTMLElement>('[data-controls]')?.dataset.controls
    expect(controls()).toBe('shown')
    await pass(IDLE_MS / 1000 + 0.1)
    expect(controls()).toBe('hidden')
    await user.pointer({ target: slide('a') ?? dialog, coords: { x: 5, y: 5 } })
    expect(controls()).toBe('shown')
  })

  it('steps with a swipe, shows its controls with a tap and closes with a swipe down', async () => {
    timelineApi()
    const { dialog } = await start()
    await picture('a')
    const controls = () => dialog.querySelector<HTMLElement>('[data-controls]')?.dataset.controls
    const touch = (from: [number, number], to: [number, number]) => {
      const surface = slide(shown() ?? '') ?? dialog
      const at = ([clientX, clientY]: [number, number]) => ({ clientX, clientY, pointerType: 'touch', isPrimary: true })
      fireEvent.pointerDown(surface, at(from))
      if (from !== to) fireEvent.pointerMove(surface, at(to))
      fireEvent.pointerUp(surface, at(to))
    }
    touch([10, 10], [10, 10])
    expect(controls()).toBe('hidden')
    touch([800, 300], [200, 300])
    await picture('b')
    expect(shown()).toBe('b')
    touch([200, 300], [800, 300])
    expect(shown()).toBe('a')
    touch([300, 100], [300, 700])
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('says so when no picture comes, and tries again', async () => {
    timelineApi()
    const { user } = await start()
    for (const id of ['a', 'b', 'c']) await picture(id, 'error')
    expect(await screen.findByText(m.slideshow_failed_title())).toBeTruthy()
    await user.click(button(m.error_retry()))
    expect(screen.queryByText(m.slideshow_failed_title())).toBeNull()
    await waitFor(() => expect(waiting().length).toBeGreaterThan(0))
    const [next] = waiting()
    await picture(next ?? '')
    expect(shown()).toBe(next)
  })

  it('says why the next month did not load, once it is there, and tries again', async () => {
    let broken = true
    timelineApi(undefined, {
      'GET /api/timeline?scope=all&month=2024-05&offset=0&limit=2000': () =>
        broken ? apiError(500, 'internal') : json(200, may),
    })
    const { user } = await start('c')
    await picture('c')
    await pass(5.1)
    const retry = await screen.findByRole('button', { name: m.error_retry() })
    expect(shown()).toBe('c')
    broken = false
    await user.click(retry)
    await picture('d')
    await waitFor(() => expect(shown()).toBe('d'))
  })
})

describe('videos and Live Photos in a slideshow', () => {
  const film = entry('v', '2024-06', 20, { kind: 'video' })
  const live = entry('l', '2024-06', 20, { livePhoto: true })
  const last = entry('z', '2024-06', 1)
  const video = (id: string) => slide(id)?.querySelector('video') ?? undefined
  const ready = (id: string) => waitFor(() => video(id) ?? Promise.reject(new Error(`no video of ${id}`)))

  it('play a video to its end, with its sound', async () => {
    timelineApi({ '2024-06': [film, last] })
    const { user } = await start('v')
    await picture('v')
    await picture('z')
    const element = await ready('v')
    expect(element.muted).toBe(false)
    expect(play).toHaveBeenCalled()
    await pass(30)
    expect(shown()).toBe('v')
    await user.keyboard('m')
    expect(element.muted).toBe(true)
    await user.keyboard(' ')
    expect(pause).toHaveBeenCalled()
    fireEvent.ended(element)
    expect(shown()).toBe('v')
    await user.keyboard(' ')
    await waitFor(() => expect(shown()).toBe('z'))
  })

  it('go on without sound where the browser refuses it', async () => {
    timelineApi({ '2024-06': [film, last] })
    play.mockRejectedValueOnce(new DOMException('no sound', 'NotAllowedError'))
    await start('v')
    await picture('v')
    const element = await ready('v')
    await screen.findByRole('button', { name: m.slideshow_unmute() })
    expect(element.muted).toBe(true)
    expect(play).toHaveBeenCalledTimes(2)
  })

  it('show the picture of a video that is not ready or does not play, for as long as a photo', async () => {
    const preparing = () => new Response(null, { status: 202, headers: { 'Retry-After': '60' } })
    timelineApi({ '2024-06': [film, last] }, { 'GET /api/assets/v/video': preparing })
    await start('v')
    await picture('v')
    await picture('z')
    // First the light version, then the original, of which the browser plays neither.
    fireEvent.error(await ready('v'))
    fireEvent.error(await ready('v'))
    expect(video('v')).toBeUndefined()
    await pass(5.1)
    expect(shown()).toBe('z')
  })

  it('leave a video that breaks', async () => {
    timelineApi({ '2024-06': [film, last] })
    await start('v')
    await picture('v')
    await picture('z')
    const element = await ready('v')
    expect(element.getAttribute('src')).toBe('/api/assets/v/video?codecs=&quality=light')
    fireEvent.error(element)
    expect(element.getAttribute('src'), 'the original').toBe('/api/assets/v/video?codecs=')
    fireEvent.loadedData(element)
    fireEvent.error(element)
    await waitFor(() => expect(shown()).toBe('z'))
  })

  it('move a Live Photo once, without sound, and then show it still', async () => {
    timelineApi({ '2024-06': [live, last] })
    await start('l')
    await picture('l')
    await picture('z')
    const element = await ready('l')
    expect(element.muted).toBe(true)
    fireEvent.playing(element)
    expect(element.classList.contains('opacity-100')).toBe(true)
    fireEvent.ended(element)
    expect(element.classList.contains('opacity-0')).toBe(true)
    expect(shown()).toBe('l')
    await pass(5.1)
    expect(shown()).toBe('z')
  })

  it('leave a Live Photo still when less motion is wanted', async () => {
    const calls = timelineApi({ '2024-06': [live, last] })
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query.includes('reduced-motion'),
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    }))
    await start('l')
    await picture('l')
    expect(shown()).toBe('l')
    expect(calls.some(({ path }) => path.includes('/video'))).toBe(false)
  })
})

describe('the screen during a slideshow', () => {
  it('stays on while it plays, and is asked for again when the page comes back', async () => {
    timelineApi()
    const release = vi.fn(() => Promise.resolve())
    const request = vi.fn(() => Promise.resolve({ release }))
    Object.defineProperty(navigator, 'wakeLock', { configurable: true, value: { request } })
    const { user } = await start()
    await picture('a')
    expect(request).toHaveBeenCalledTimes(1)
    await user.keyboard(' ')
    expect(release).toHaveBeenCalledTimes(1)
    await user.keyboard(' ')
    expect(request).toHaveBeenCalledTimes(2)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(release).toHaveBeenCalledTimes(2))
    Reflect.deleteProperty(navigator, 'wakeLock')
  })

  it('is taken whole, and leaving that ends the slideshow', async () => {
    timelineApi()
    let whole: Element | null = null
    const change = () => fireEvent(document, new Event('fullscreenchange'))
    Object.defineProperties(document, {
      fullscreenEnabled: { configurable: true, value: true },
      fullscreenElement: { configurable: true, get: () => whole },
    })
    document.documentElement.requestFullscreen = vi.fn(() => {
      whole = document.documentElement
      return Promise.resolve()
    })
    await start()
    expect(document.documentElement.requestFullscreen).toHaveBeenCalledOnce()
    act(change)
    await picture('a')
    whole = null
    act(change)
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    Reflect.deleteProperty(document, 'fullscreenEnabled')
    Reflect.deleteProperty(document, 'fullscreenElement')
  })
})

describe('the ways into a slideshow', () => {
  const entryOf = () => screen.findByRole('menuitem', { name: m.slideshow() })

  it('starts with the key from the first tile in view', async () => {
    timelineApi()
    const { user } = renderApp('/')
    await tile('c')
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      return DOMRect.fromRect({ height: this.getAttribute('data-asset-id') === 'b' ? 200 : 100 })
    })
    await user.keyboard('s')
    await slideshow()
    expect(waiting()[0]).toBe('b')
  })

  it('starts from the photo of the menu', async () => {
    timelineApi()
    const { user } = renderApp('/')
    await user.pointer({ keys: '[MouseRight]', target: await tile('b') })
    await user.click(await entryOf())
    await slideshow()
    expect(waiting()).toEqual(['b', 'c', 'd'])
  })

  it('shows a selection and nothing else', async () => {
    timelineApi()
    const { user } = renderApp('/')
    for (const id of ['a', 'c']) {
      const circle = within((await tile(id)).parentElement ?? document.body)
      await user.click(circle.getByRole('button', { name: m.tile_select() }))
    }
    await user.keyboard('s')
    await slideshow()
    expect(waiting()).toEqual(['a', 'c'])
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    // The selection is still there.
    const bar = screen.getByRole('toolbar', { name: m.selection_label() })
    await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
    await user.click(await entryOf())
    await slideshow()
    expect(waiting()).toEqual(['a', 'c'])
  })

  it('leaves the viewer at the photo it ended with', async () => {
    timelineApi()
    const { router, user } = renderApp('/photos/a')
    const viewer = await screen.findByRole('dialog')
    await within(viewer).findByRole('button', { name: m.action_edit() })
    await user.keyboard('s')
    await slideshow()
    await picture('a')
    await user.keyboard('{ArrowRight}')
    await picture('b')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    await waitFor(() => expect(screen.getAllByRole('dialog')).toHaveLength(1))
  })

  it('shows an album from its menu, with the photos seen through it alone', async () => {
    const lake = albumOf({ id: '01890a5d-ac96-774b-bcce-b302099a8100', name: 'Lake', assetCount: 2 })
    timelineApi(undefined, {
      'GET /api/albums': () => json(200, [lake]),
      [`GET /api/albums/${lake.id}/assets`]: () =>
        json(200, {
          items: [sharedItem('x', ben), ownItem(summary(june[0] ?? entry('a', '2024-06')))],
          hasMore: false,
        }),
    })
    const { user } = renderApp(`/albums/${lake.id}`)
    await user.click(await screen.findByRole('button', { name: m.slideshow() }))
    await slideshow()
    await waitFor(() => expect(waiting()).toEqual(['x', 'a']))
    expect(slide('x')?.querySelector('img')?.getAttribute('src')).toBe(`/api/albums/${lake.id}/assets/x/preview`)
    expect(slide('a')?.querySelector('img')?.getAttribute('src')).toBe('/api/assets/a/preview?v=AAAA')
  })

  it('says so for an album without photos', async () => {
    const lake = albumOf({ id: '01890a5d-ac96-774b-bcce-b302099a8100', name: 'Lake', assetCount: 1 })
    timelineApi(undefined, {
      'GET /api/albums': () => json(200, [lake]),
      [`GET /api/albums/${lake.id}/assets`]: () => json(200, { items: [], hasMore: false }),
    })
    const { user } = renderApp(`/albums/${lake.id}`)
    await user.click(await screen.findByRole('button', { name: m.slideshow() }))
    expect(await screen.findByText(m.slideshow_empty())).toBeTruthy()
  })

  it('shows a person from their card', async () => {
    const emma = person(1, 'Emma')
    const calls = timelineApi(undefined, {
      'GET /api/people': () => json(200, { enabled: true, people: [emma], hasMore: false }),
    })
    const { user } = renderApp('/people')
    await user.click(await screen.findByRole('button', { name: m.person_actions({ name: 'Emma' }) }))
    await user.click(await entryOf())
    await slideshow()
    await waitFor(() => expect(waiting()).toEqual(['a', 'b', 'c']))
    expect(calls.some(({ path }) => path.startsWith('/api/timeline?') && path.includes(emma.id))).toBe(true)
  })

  it('shows a memory from its page', async () => {
    timelineApi(undefined, {
      'GET /api/memories': () =>
        json(200, [{ year: 2024, count: 3, firstDay: '2024-06-20', lastDay: '2024-06-20', cover: june }]),
      'GET /api/memories/2024': () => json(200, { assets: june, hasMore: false }),
    })
    const { user } = renderApp('/memories/2026-06-20/2024')
    await user.click(await screen.findByRole('button', { name: m.slideshow() }))
    await slideshow()
    await waitFor(() => expect(waiting()).toEqual(['a', 'b', 'c']))
  })

  it('shows the album of a link to a visitor, page after page', async () => {
    const BASE = '/api/public/links/k3J9q0bW6yLx2Pz5Rt8Uv1Hs4Dg7Fj0Ac3Eb6Ni9Ml2'
    const asset = (id: string): PublicAsset => ({
      id,
      kind: 'image',
      capturedLocal: '2024-05-01T12:00:00',
      width: 4000,
      height: 3000,
      durationMs: null,
      livePhoto: false,
      thumbhash: null,
    })
    mockApi({
      [`GET ${BASE}`]: () => json(200, { title: 'Summer', assetCount: 3, allowDownloads: false }),
      [`GET ${BASE}/assets`]: ({ path }) =>
        path.includes('offset=0&')
          ? json(200, { assets: [asset('a'), asset('b')], hasMore: true })
          : json(200, { assets: [asset('c')], hasMore: false }),
    })
    const { user } = renderApp('/s/k3J9q0bW6yLx2Pz5Rt8Uv1Hs4Dg7Fj0Ac3Eb6Ni9Ml2')
    await user.click(await screen.findByRole('button', { name: m.slideshow() }))
    await slideshow()
    await waitFor(() => expect(waiting()).toEqual(['a', 'b', 'c']))
    expect(slide('a')?.querySelector('img')?.getAttribute('src')).toBe(`${BASE}/assets/a/preview`)
  })
})
