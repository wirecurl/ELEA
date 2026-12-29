import { act, cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { formatList, formatMonth } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { chooseLibrary, libraryFilter, me, renderApp, serverApi, shellApi } from '@/test/app'
import { withResizeObserver } from '@/test/layout'
import { bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  localStorage.clear()
  vi.unstubAllGlobals()
})

const june = [entry('a', '2024-06', 20, { favourite: true }), entry('b', '2024-06', 10), entry('c', '2024-06', 2)]
const may = [entry('d', '2024-05', 31, { kind: 'video', durationMs: 75_000 }), entry('e', '2024-05', 1, { raw: true })]

function timelineApi(overrides: Record<string, () => Response> = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 3), bucket('2024-05', 2)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, june),
    'GET /api/timeline?scope=all&month=2024-05&offset=0&limit=2000': () => json(200, may),
    ...overrides,
  })
}

/** A turn of the wheel; happy-dom leaves out the modifier keys of wheel events. */
function wheel(deltaY: number, ctrlKey: boolean) {
  const event = new WheelEvent('wheel', { deltaY, bubbles: true, cancelable: true })
  Object.defineProperty(event, 'ctrlKey', { value: ctrlKey })
  return event
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)

describe('timeline', () => {
  it('heads each month with its count and shows its assets newest first', async () => {
    timelineApi()
    renderApp('/')

    expect(await screen.findByRole('heading', { level: 2, name: formatMonth('2024-06') })).toBeTruthy()
    expect(screen.getByRole('heading', { level: 2, name: formatMonth('2024-05') })).toBeTruthy()
    expect(screen.getAllByText(m.timeline_count({ count: 3, shown: '3' })).length).toBeGreaterThan(0)
    await waitFor(() => expect(tile('e')).toBeTruthy())
    const ids = [...document.querySelectorAll('[data-asset-id]')].map((element) =>
      element.getAttribute('data-asset-id'),
    )
    expect(ids).toEqual(['a', 'b', 'c', 'd', 'e'])
    expect(tile('a')?.getAttribute('aria-label')).toContain(m.tile_favourite())
    expect(tile('d')?.getAttribute('aria-label')).toContain(m.tile_video())
    expect(tile('d')?.textContent).toContain('1:15')
    expect(tile('e')?.textContent).toContain(m.tile_raw())
    expect(libraryFilter(m.library_both())).toBeNull()
  })

  it('leaves its headings the room larger text takes', async () => {
    document.documentElement.style.fontSize = '32px'
    try {
      timelineApi()
      renderApp('/')
      const heading = await screen.findByRole('heading', { level: 2, name: formatMonth('2024-06') })
      expect(heading.closest<HTMLElement>('[data-heading]')?.style.height).toBe('136px')
    } finally {
      document.documentElement.style.fontSize = ''
    }
  })

  it('switches between both libraries and one of them for a member of the shared library', async () => {
    const calls = timelineApi({
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/timeline/buckets?scope=shared': () => json(200, []),
    })
    const { router, user } = renderApp('/')

    await chooseLibrary(user, m.library_both(), m.library_shared())

    expect(await screen.findByText(m.photos_empty_shared_title())).toBeTruthy()
    expect(router.state.location.search).toEqual({ scope: 'shared' })
    expect(calls.map((call) => call.path)).toContain('/api/timeline/buckets?scope=shared')
    expect(libraryFilter(m.library_shared())).toBeTruthy()
  })

  it('marks what is shared only beside the own library, and Live Photos everywhere', async () => {
    const mixed = [entry('a', '2024-06', 20, { libraryId: shared.id, livePhoto: true }), entry('b', '2024-06', 10)]
    timelineApi({
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 2)]),
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, mixed),
      'GET /api/timeline/buckets?scope=shared': () => json(200, [bucket('2024-06', 1)]),
      'GET /api/timeline?scope=shared&month=2024-06&offset=0&limit=2000': () => json(200, mixed.slice(0, 1)),
    })
    const { user } = renderApp('/')
    const marks = (id: string) =>
      [...(tile(id)?.querySelectorAll<SVGElement>('[data-mark]') ?? [])].map((mark) => mark.dataset.mark)

    await waitFor(() => expect(tile('a')).toBeTruthy())
    expect(marks('a')).toEqual(['shared', 'live'])
    expect(tile('a')?.getAttribute('aria-label')).toContain(m.tile_live_photo())
    expect(tile('a')?.getAttribute('aria-label')).toContain(m.tile_shared())
    expect(marks('b')).toEqual([])
    expect(tile('b')?.getAttribute('aria-label')).not.toContain(m.tile_shared())

    await chooseLibrary(user, m.library_both(), m.library_shared())
    await waitFor(() => expect(marks('a')).toEqual(['live']))
    expect(tile('a')?.getAttribute('aria-label')).not.toContain(m.tile_shared())
  })

  it('says when a library has nothing yet', async () => {
    timelineApi({ 'GET /api/timeline/buckets?scope=all': () => json(200, []) })
    renderApp('/')

    expect(await screen.findByText(m.photos_empty_title())).toBeTruthy()
  })

  it('offers to try again when the months cannot be loaded', async () => {
    let fail = true
    timelineApi({
      'GET /api/timeline/buckets?scope=all': () =>
        fail ? apiError(400, 'invalid_request') : json(200, [bucket('2024-06', 3)]),
    })
    const { user } = renderApp('/')

    expect(await screen.findByText(m.error_invalid_request())).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    expect(await screen.findByRole('heading', { level: 2, name: formatMonth('2024-06') })).toBeTruthy()
  })

  it('offers to try again when a month cannot be loaded', async () => {
    let fail = true
    timelineApi({
      'GET /api/timeline?scope=all&month=2024-05&offset=0&limit=2000': () =>
        fail ? apiError(400, 'invalid_request') : json(200, may),
    })
    const { user } = renderApp('/')

    expect(await screen.findByText(m.timeline_part_error())).toBeTruthy()
    expect(tile('a')).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    await waitFor(() => expect(tile('e')).toBeTruthy())
  })

  it('moves the focus with the arrow keys and opens an asset with Enter', async () => {
    timelineApi({ 'GET /api/assets/b': () => apiError(404, 'asset_not_found') })
    const { router, user } = renderApp('/')
    await waitFor(() => expect(tile('e')).toBeTruthy())
    expect(tile('a')?.tabIndex).toBe(0)
    expect(tile('b')?.tabIndex).toBe(-1)

    tile('a')?.focus()
    await user.keyboard('{ArrowRight}')
    expect(document.activeElement).toBe(tile('b'))
    expect(tile('b')?.tabIndex).toBe(0)
    await user.keyboard('{ArrowLeft}{ArrowLeft}')
    expect(document.activeElement).toBe(tile('a'))
    await user.keyboard('{ArrowDown}')
    expect(document.activeElement).toBe(tile('d'))

    tile('b')?.focus()
    await user.keyboard('{Enter}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
  })

  it('shows the favourites by month and opens one in a viewer of the favourites', async () => {
    mockApi({
      ...shellApi(),
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal, shared]),
      'GET /api/timeline/buckets?scope=personal&view=favourites': () => json(200, [bucket('2024-06', 1)]),
      'GET /api/timeline?scope=personal&view=favourites&month=2024-06&offset=0&limit=2000': () =>
        json(200, june.slice(0, 1)),
      'GET /api/timeline/buckets?scope=shared&view=favourites': () => json(200, []),
      'GET /api/assets/a': () => json(200, detail(june[0] ?? entry('a', '2024-06'))),
    })
    const { router, user } = renderApp('/favourites?scope=personal')
    await waitFor(() => expect(tile('a')).toBeTruthy())
    expect(tile('b')).toBeNull()

    await user.click(tile('a') ?? document.body)
    await waitFor(() => expect(router.state.location.pathname).toBe('/favourites/a'))
    await screen.findByRole('dialog')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/favourites'))

    await chooseLibrary(user, m.library_personal(), m.library_shared())
    await waitFor(() => expect(router.state.location.search).toEqual({ scope: 'shared' }))
    expect(router.state.location.pathname).toBe('/favourites')
    expect(await screen.findByText(m.favourites_empty_title())).toBeTruthy()
  })

  it('goes by when photos were added, says so, and remembers it, also in the viewer', async () => {
    const added = [entry('c', '2020-01', 2), entry('a', '2024-06', 20)]
    const calls = timelineApi({
      'GET /api/timeline/buckets?scope=all&order=added': () => json(200, [bucket('2026-01', 2)]),
      'GET /api/timeline?scope=all&order=added&month=2026-01&offset=0&limit=2000': () => json(200, added),
      'GET /api/assets/c': () => json(200, detail(added[0] ?? entry('c', '2020-01'))),
      'GET /api/assets/a': () => json(200, detail(added[1] ?? entry('a', '2024-06'))),
    })
    const { user } = renderApp('/')
    await user.click(await screen.findByRole('button', { name: m.sort_label() }))
    expect(screen.getByRole('menuitemradio', { name: m.sort_captured() }).getAttribute('aria-checked')).toBe('true')
    await user.click(screen.getByRole('menuitemradio', { name: m.sort_added() }))

    const heading = m.timeline_added({ month: formatMonth('2026-01') })
    expect(await screen.findByRole('heading', { level: 2, name: heading })).toBeTruthy()
    await waitFor(() => expect([...document.querySelectorAll('[data-asset-id]')]).toHaveLength(2))
    cleanup()

    // Opened by its address, the viewer finds the month by when the photo was added.
    const { router } = renderApp('/photos/c')
    await screen.findByRole('dialog')
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/a'))
    expect(calls.map((call) => call.path)).not.toContain('/api/timeline?scope=all&month=2020-01&offset=0&limit=2000')
  })

  it('offers no other order for a part of the photos', async () => {
    localStorage.setItem('elea-timeline-order', 'added')
    timelineApi({
      'GET /api/timeline/buckets?scope=all&view=favourites': () => json(200, [bucket('2024-06', 1)]),
      'GET /api/timeline?scope=all&view=favourites&month=2024-06&offset=0&limit=2000': () =>
        json(200, june.slice(0, 1)),
    })
    renderApp('/favourites')

    expect(await screen.findByRole('heading', { level: 2, name: formatMonth('2024-06') })).toBeTruthy()
    await waitFor(() => expect(tile('a')).toBeTruthy())
    expect(screen.queryByRole('button', { name: m.sort_label() })).toBeNull()
  })

  it('stays at the top of the page when loaded months change the layout', async () => {
    // The header's height is known before the grid's place, which once moved the page by the difference.
    const height = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      return new DOMRect(0, 0, 0, this.tagName === 'HEADER' ? 64 : 0)
    })
    const scroll = vi.spyOn(window, 'scrollTo')
    try {
      // The buckets promise square photos; the loaded ones are wide, so the grid is laid out again.
      timelineApi()
      renderApp('/')
      await waitFor(() => expect(tile('e')).toBeTruthy())

      // Only the router's scroll to the top of a new page, never one further down.
      const moved = scroll.mock.calls.filter((call: unknown[]) => {
        const [target] = call
        return typeof target === 'object' && target !== null && 'top' in target ? target.top !== 0 : target !== 0
      })
      expect(moved).toEqual([])
      expect(window.scrollY).toBe(0)
    } finally {
      height.mockRestore()
      scroll.mockRestore()
    }
  })

  it('keeps the photos in view in place when something above them appears or goes', async () => {
    let top = 100
    const rects = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this.tagName === 'HEADER') return new DOMRect(0, 0, 0, 64)
      // The grid: the element that lets the page pan vertically on touch.
      return new DOMRect(0, this.classList.contains('touch-pan-y') ? top - window.scrollY : 0, 0, 0)
    })
    const resized = withResizeObserver()
    try {
      timelineApi()
      renderApp('/')
      await waitFor(() => expect(tile('e')).toBeTruthy())
      const move = (to: number) => {
        top = to
        act(resized)
      }

      window.scrollTo(0, 300)
      move(260)
      expect(window.scrollY).toBe(460)
      move(100)
      expect(window.scrollY).toBe(300)

      // At the top of the page, what appears is to be seen.
      window.scrollTo(0, 0)
      move(260)
      expect(window.scrollY).toBe(0)
    } finally {
      rects.mockRestore()
      window.scrollTo(0, 0)
    }
  })

  it('stays where it is under the viewer as an asset opens', async () => {
    timelineApi({ 'GET /api/assets/b': () => json(200, detail(june[1] ?? entry('b', '2024-06'))) })
    const { router, user } = renderApp('/')
    await waitFor(() => expect(tile('b')).toBeTruthy())
    window.scrollTo(0, 1)

    await user.click(tile('b') ?? document.body)
    await screen.findByRole('dialog')
    await waitFor(() => expect(router.state.status).toBe('idle'))
    expect(router.state.location.pathname).toBe('/photos/b')
    expect(window.scrollY).toBe(1)
    window.scrollTo(0, 0)
  })

  it('leaves the header without a month at the top of the page when its height has a fraction', async () => {
    // Browsers round offsetHeight; the grid's top below a header of 63.5 pixels is not.
    const rounded = vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockImplementation(function (
      this: HTMLElement,
    ) {
      return this.tagName === 'HEADER' ? 64 : 0
    })
    const rects = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this.tagName === 'HEADER') return new DOMRect(0, 0, 0, 63.5)
      // The grid: the element that lets the page pan vertically on touch.
      return new DOMRect(0, this.classList.contains('touch-pan-y') ? 63.5 : 0, 0, 0)
    })
    try {
      timelineApi()
      renderApp('/')
      await waitFor(() => expect(tile('e')).toBeTruthy())
      window.dispatchEvent(new Event('scroll'))

      expect(document.querySelector('[data-header-title]')).toBeNull()
    } finally {
      rounded.mockRestore()
      rects.mockRestore()
    }
  })

  it('names the places of a month under its heading and the month in view in the header', async () => {
    timelineApi({
      'GET /api/timeline/buckets?scope=all': () =>
        json(200, [bucket('2024-06', 3, { places: ['Lisbon', 'Porto'], morePlaces: 2 }), bucket('2024-05', 2)]),
    })
    renderApp('/')
    const places = formatList(['Lisbon', 'Porto', m.timeline_more_places({ count: 2, shown: '2' })])

    expect(await screen.findByText(`${places} · ${m.timeline_count({ count: 3, shown: '3' })}`)).toBeTruthy()
    expect(screen.getByText(m.timeline_count({ count: 2, shown: '2' }))).toBeTruthy()
    expect(document.querySelector('[data-header-title]')).toBeNull()

    // A heading that has only begun to go under the header is named there already.
    window.scrollTo(0, 1)
    window.dispatchEvent(new Event('scroll'))

    await waitFor(() =>
      expect(document.querySelector('[data-header-title]')?.textContent).toBe(
        `${formatMonth('2024-06')}${places} · ${m.timeline_count({ count: 3, shown: '3' })}`,
      ),
    )
    window.scrollTo(0, 0)
  })

  it('glides the tiles for as long as the design token says, also once minified to seconds', async () => {
    document.documentElement.style.setProperty('--duration-morph', '.36s')
    try {
      timelineApi()
      const { user } = renderApp('/')
      await waitFor(() => expect(tile('e')).toBeTruthy())

      await user.click(screen.getByRole('button', { name: m.timeline_zoom_out() }))
      const glide = await waitFor(() => {
        const animation = tile('a')?.closest<HTMLElement>('[data-index]')?.getAnimations()[0]
        if (!animation) throw new Error('no glide yet')
        return animation
      })
      expect(glide.effect?.getTiming().duration).toBeCloseTo(360)
    } finally {
      document.documentElement.style.removeProperty('--duration-morph')
    }
  })

  it('zooms with the buttons, the keys, also on a focused zoom button, and Ctrl with the wheel', async () => {
    timelineApi()
    const { user } = renderApp('/')
    await waitFor(() => expect(tile('e')).toBeTruthy())
    const size = () => Number.parseFloat(tile('e')?.closest<HTMLElement>('[data-index]')?.style.width ?? '')
    const start = size()

    await user.click(screen.getByRole('button', { name: m.timeline_zoom_out() }))
    await waitFor(() => expect(size()).toBeLessThan(start))
    const smaller = size()
    tile('a')?.focus()
    await user.keyboard('-')
    await waitFor(() => expect(size()).toBeLessThan(smaller))
    tile('a')?.focus()
    await user.keyboard('=')
    await waitFor(() => expect(size()).toBe(smaller))
    screen.getByRole('button', { name: m.timeline_zoom_out() }).focus()
    await user.keyboard('-')
    await waitFor(() => expect(size()).toBeLessThan(smaller))
    await user.keyboard('+')
    await waitFor(() => expect(size()).toBe(smaller))
    fireEvent(tile('a') ?? document.body, wheel(-100, true))
    await waitFor(() => expect(size()).toBe(start))
    fireEvent(tile('a') ?? document.body, wheel(-100, false))
    expect(size()).toBe(start)
    expect(tile('a')).toBeTruthy()
  })

  it('takes picked assets out of the archive', async () => {
    let restored = false
    const calls = mockApi({
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      ...serverApi,
      'GET /api/assets/d': () => json(200, detail(may[0] ?? entry('d', '2024-05'))),
      'GET /api/timeline/buckets?scope=all&view=archive': () => json(200, [bucket('2024-05', 2)]),
      'GET /api/timeline?scope=all&view=archive&month=2024-05&offset=0&limit=2000': () =>
        json(200, restored ? may.slice(1) : may),
      'POST /api/commands': (call) => {
        restored = true
        return applied(call)
      },
    })
    const { user } = renderApp('/archive')
    await waitFor(() => expect(tile('e')).toBeTruthy())

    tile('d')?.focus()
    await user.keyboard(' ')
    await user.click(await screen.findByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.action_unarchive() }))

    expect(commandsIn(calls)).toEqual([{ type: 'setArchived', assetIds: ['d'], archived: false }])
    await waitFor(() => expect(tile('d')).toBeNull())
  })
})
