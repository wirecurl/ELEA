import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'
import { formatCount, formatMonth } from '@/lib/format'
import { aspectCode } from '@/lib/timeline/aspects'
import { PART_SIZE } from '@/lib/timeline/parts'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  window.scrollTo(0, 0)
  restoreWidth()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const MONTH = '2024-06'
/** Two whole parts and a bit. */
const COUNT = 2 * PART_SIZE + 500
const imported = (count: number) => Array.from({ length: count }, (_, index) => entry(`p${index}`, MONTH, 20))

type Handlers = Parameters<typeof mockApi>[0]

/** A library with one large month; `month.assets` is what the server has of it now. */
function largeMonth(overrides: Handlers = {}, count = COUNT) {
  const month: { assets: TimelineAsset[] } = { assets: imported(count) }
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets': () =>
      json(200, [bucket(MONTH, month.assets.length, { aspects: aspectCode(1.5).repeat(month.assets.length) })]),
    'GET /api/timeline': ({ path }) => {
      const query = new URL(path, 'http://test').searchParams
      const offset = Number(query.get('offset'))
      return json(200, month.assets.slice(offset, offset + Number(query.get('limit'))))
    },
    'POST /api/commands': applied,
    ...Object.fromEntries(month.assets.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    ...overrides,
  })
  /** The parts asked for so far, by the first asset of each. */
  const offsets = () =>
    calls
      .filter(({ path }) => path.startsWith('/api/timeline?'))
      .map(({ path }) => Number(new URL(path, 'http://test').searchParams.get('offset')))
  return { month, calls, offsets }
}

const tile = (id: string) =>
  waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject(new Error(id)))
/** The first photo shown of the part that begins with `first`, once it is loaded. */
const shownFrom = (first: number) =>
  waitFor(() => {
    const ids = [...document.querySelectorAll<HTMLElement>('[data-asset-id]')].map((shown) => shown.dataset.assetId)
    const found = ids.map((id) => Number(id?.slice(1))).find((index) => index >= first && index < first + PART_SIZE)
    return found ?? Promise.reject(new Error(`none from ${first}`))
  })
const pickButton = async (id: string) =>
  within((await tile(id)).parentElement ?? document.body).getByRole('button', { name: m.tile_select() })
const gridHeight = () => document.querySelector<HTMLElement>('.touch-pan-y')?.style.height
const count = (selected: number) => m.selection_count({ shown: formatCount(selected) })

/** The photos shown, by their places in the month. */
const shownAt = () =>
  new Map(
    [...document.querySelectorAll<HTMLElement>('[data-asset-id]')].map((shown) => [
      Number(shown.closest<HTMLElement>('[data-index]')?.dataset.index),
      shown.dataset.assetId,
    ]),
  )

/** Long enough for what is answered, and for what is asked because of it, to be shown. */
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 100)))

/** Scrolls to a tile's place, whether it is loaded or not. */
function scrollTo(share: number) {
  act(() => {
    window.scrollTo(0, share * Number.parseFloat(gridHeight() ?? '0'))
    fireEvent.scroll(window)
  })
}

describe('a month of thousands of photos', () => {
  it('loads the part in view, and the others where they are looked at, without moving anything', async () => {
    const { offsets } = largeMonth()
    renderApp('/')
    await tile('p0')
    expect(offsets()).toEqual([0])
    const height = gridHeight()

    scrollTo(0.97)
    await shownFrom(2 * PART_SIZE)
    expect(offsets()).toEqual([0, 2 * PART_SIZE])
    expect(gridHeight()).toBe(height)
  })

  it('neither repeats nor misses a photo when the month changed between two parts', async () => {
    const { month, calls, offsets } = largeMonth()
    const { user } = renderApp('/')
    await tile('p0')
    act(() => FakeEventSource.opened[0]?.change(1))

    month.assets = [entry('new', MONTH, 21), ...month.assets]
    scrollTo(0.6)
    await shownFrom(PART_SIZE)
    act(() => FakeEventSource.opened[0]?.change(2))
    await waitFor(() => expect(offsets()).toEqual([0, PART_SIZE, 0, PART_SIZE]))

    month.assets = month.assets.filter(({ id }) => id !== 'p5')
    act(() => FakeEventSource.opened[0]?.change(3))
    await waitFor(() => expect(offsets()).toHaveLength(6))
    await user.keyboard('{Control>}a{/Control}')
    await waitFor(() => expect(screen.getByText(count(COUNT))).toBeTruthy())
    await user.click(screen.getByRole('button', { name: m.action_favourite() }))
    await waitFor(() => {
      const sent = commandsIn(calls).flatMap((command) => ('assetIds' in command ? command.assetIds : []))
      expect(sent).toHaveLength(COUNT)
      expect(new Set(sent)).toEqual(new Set(month.assets.map(({ id }) => id)))
    })
  })

  it.each(['part', 'buckets'] as const)(
    'has every photo once when a month grows into two parts and shrinks again, the %s answered first',
    async (first) => {
      let release = Promise.resolve()
      const later = async (what: typeof first, answer: () => Response) => {
        if (what !== first) await release
        return answer()
      }
      const { month } = largeMonth(
        {
          'GET /api/timeline/buckets': () =>
            later('buckets', () =>
              json(200, [bucket(MONTH, month.assets.length, { aspects: aspectCode(1.5).repeat(month.assets.length) })]),
            ),
          'GET /api/timeline': ({ path }) => {
            const query = new URL(path, 'http://test').searchParams
            const offset = Number(query.get('offset'))
            const limit = Number(query.get('limit') ?? Infinity)
            return later('part', () => json(200, month.assets.slice(offset, offset + limit)))
          },
        },
        PART_SIZE - 1,
      )
      renderApp('/')
      await tile('p0')
      const all = month.assets
      let seq = 1
      act(() => FakeEventSource.opened[0]?.change(seq))
      const becomes = async (assets: TimelineAsset[]) => {
        month.assets = assets
        let answerLater = () => {}
        release = new Promise((resolve) => {
          answerLater = resolve
        })
        act(() => FakeEventSource.opened[0]?.change((seq += 1)))
        await settle()
        answerLater()
        for (const share of [0, 1]) {
          scrollTo(share)
          const index = share * (assets.length - 1)
          await waitFor(() => expect(shownAt().get(index)).toBe(assets[index]?.id))
          await settle()
          expect([...shownAt()].filter(([at, id]) => assets[at]?.id !== id)).toEqual([])
        }
      }

      await becomes([entry('new1', MONTH, 22), entry('new2', MONTH, 21), ...all])
      await becomes(all)
    },
  )

  it('says when a part cannot be loaded, keeps the others, and loads it on demand', async () => {
    let broken = true
    const { month, offsets } = largeMonth({
      [`GET /api/timeline?scope=all&month=${MONTH}&offset=${2 * PART_SIZE}&limit=${PART_SIZE}`]: () =>
        broken ? apiError(400, 'invalid_request') : json(200, month.assets.slice(2 * PART_SIZE)),
    })
    const { user } = renderApp('/')
    await tile('p0')
    const height = gridHeight()
    scrollTo(0.97)
    const alert = await screen.findByRole('alert')
    expect(within(alert).getByText(m.timeline_part_error())).toBeTruthy()
    expect(gridHeight()).toBe(height)

    broken = false
    await user.click(within(alert).getByRole('button', { name: m.error_retry() }))
    await shownFrom(2 * PART_SIZE)
    expect(screen.queryByText(m.timeline_part_error())).toBeNull()
    expect(offsets().filter((offset) => offset === 0)).toHaveLength(1)
  })

  it('picks the whole month once the rest of it is loaded, and nothing when that fails', async () => {
    let broken = true
    const { month, offsets } = largeMonth({
      [`GET /api/timeline?scope=all&month=${MONTH}&offset=${2 * PART_SIZE}&limit=${PART_SIZE}`]: () =>
        broken ? apiError(400, 'invalid_request') : json(200, month.assets.slice(2 * PART_SIZE)),
    })
    const { user } = renderApp('/')
    await tile('p0')
    const name = m.timeline_select_month({ month: formatMonth(MONTH) })

    await user.click(screen.getByRole('button', { name }))
    expect(await screen.findByText(m.selection_all_failed())).toBeTruthy()
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()

    broken = false
    await user.click(screen.getByRole('button', { name }))
    expect(await screen.findByText(count(COUNT))).toBeTruthy()
    expect(new Set(offsets())).toEqual(new Set([0, PART_SIZE, 2 * PART_SIZE]))
    await user.click(screen.getByRole('button', { name: m.timeline_deselect_month({ month: formatMonth(MONTH) }) }))
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()
  })

  it('picks a range with the photos between that were never loaded', async () => {
    const { offsets } = largeMonth()
    const { user } = renderApp('/')
    await user.click(await pickButton('p2'))
    scrollTo(0.97)
    const last = await shownFrom(2 * PART_SIZE)
    const button = await pickButton(`p${last}`)
    expect(offsets()).not.toContain(PART_SIZE)

    await user.keyboard('{Shift>}')
    await user.click(button)
    await user.keyboard('{/Shift}')
    expect(await screen.findByText(count(last - 1))).toBeTruthy()
    expect(offsets()).toContain(PART_SIZE)
  })

  it('opens a photo by its address in the part it is in, and goes on to the next part', async () => {
    const id = `p${2 * PART_SIZE - 1}`
    const { offsets } = largeMonth({
      [`GET /api/timeline/positions/${id}?scope=all`]: () => json(200, { month: MONTH, index: 2 * PART_SIZE - 1 }),
    })
    const { router, user } = renderApp(`/photos/${id}`)
    await screen.findByRole('dialog')
    await waitFor(() => expect(offsets()).toContain(2 * PART_SIZE))
    expect(offsets()).toContain(PART_SIZE)

    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/photos/p${2 * PART_SIZE}`))
    await user.keyboard('{ArrowLeft}{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/photos/p${2 * PART_SIZE - 2}`))
  })
})
