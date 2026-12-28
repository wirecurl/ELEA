import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, summary, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  document.getSelection()?.removeAllRanges()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const MONTHS = ['2024-08', '2024-07', '2024-06', '2024-05', '2024-04', '2024-03', '2024-02', '2024-01']
const PER_MONTH = 150
const TOTAL = MONTHS.length * PER_MONTH
const OLDEST = '/api/timeline?scope=all&month=2024-01&offset=0&limit=2000'
const assetsOf = (month: string) =>
  Array.from({ length: PER_MONTH }, (_, index) => entry(`${month}-${index}`, month, 20))

type Handlers = Parameters<typeof mockApi>[0]

const libraryApi = (overrides: Handlers = {}) =>
  mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () =>
      json(
        200,
        MONTHS.map((month) => bucket(month, PER_MONTH)),
      ),
    ...Object.fromEntries(
      MONTHS.map((month) => [
        `GET /api/timeline?scope=all&month=${month}&offset=0&limit=2000`,
        () => json(200, assetsOf(month)),
      ]),
    ),
    'GET /api/assets/2024-08-0': () => json(200, detail(entry('2024-08-0', '2024-08', 20))),
    'POST /api/commands': applied,
    ...overrides,
  })

const shown = (id: string) => waitFor(() => document.querySelector(`[data-asset-id="${id}"]`) ?? Promise.reject(id))
const bar = () => screen.findByRole('toolbar', { name: m.selection_label() })
const noBar = () => expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()
const count = (selected: number) => m.selection_count({ shown: formatCount(selected) })
const monthsAsked = (calls: ReturnType<typeof mockApi>) =>
  calls
    .filter(({ path }) => path.startsWith('/api/timeline?'))
    .map(({ path }) => new URL(path, 'http://test').searchParams.get('month'))

describe('selecting all', () => {
  it('waits for the months not loaded yet, then acts on every photo and fetches them again once', async () => {
    let answer: () => void = () => undefined
    const calls = libraryApi({
      [`GET ${OLDEST}`]: () =>
        new Promise((resolve) => {
          answer = () => resolve(json(200, assetsOf('2024-01')))
        }),
    })
    const { user } = renderApp('/')
    await shown('2024-08-0')
    expect(monthsAsked(calls)).not.toContain('2024-01')

    await user.keyboard('{Control>}a{/Control}')
    const waiting = await bar()
    expect(within(waiting).getByText(m.selection_all_waiting())).toBeTruthy()
    const loaded = m.selection_all_loaded({ shown: formatCount(TOTAL - PER_MONTH) })
    expect(await within(waiting).findByText(loaded)).toBeTruthy()
    expect(within(waiting).queryByRole('button', { name: m.action_favourite() })).toBeNull()

    await waitFor(() => expect(monthsAsked(calls)).toContain('2024-01'))
    answer()
    expect(await screen.findByText(count(TOTAL))).toBeTruthy()
    const all = within(await bar()).getByRole('button', { name: m.selection_all() })
    expect(all.getAttribute('aria-disabled')).toBe('true')

    const before = calls.length
    await user.click(within(await bar()).getByRole('button', { name: m.action_favourite() }))
    await waitFor(() => expect(monthsAsked(calls.slice(before))).toHaveLength(MONTHS.length))
    const sent = commandsIn(calls).flatMap((command) => ('assetIds' in command ? [command.assetIds] : []))
    expect(sent.map((ids) => ids.length)).toEqual([1000, TOTAL - 1000])
    expect(new Set(sent.flat())).toEqual(new Set(MONTHS.flatMap(assetsOf).map(({ id }) => id)))
    answer()
  })

  it('is stopped by Escape without picking anything, and Escape clears it once done', async () => {
    let answer: () => void = () => undefined
    libraryApi({
      [`GET ${OLDEST}`]: () =>
        new Promise((resolve) => {
          answer = () => resolve(json(200, assetsOf('2024-01')))
        }),
    })
    const { user } = renderApp('/')
    await shown('2024-08-0')

    await user.keyboard('{Control>}a{/Control}')
    await screen.findByText(m.selection_all_waiting())
    await user.keyboard('{Escape}')
    noBar()
    answer()

    await user.keyboard('{Meta>}a{/Meta}')
    await screen.findByText(m.selection_all_waiting())
    await waitFor(() => {
      answer()
      expect(screen.getByText(count(TOTAL))).toBeTruthy()
    })
    await user.keyboard('{Escape}')
    noBar()
  })

  it('leaves the keys working while the focus is on its button, which has nothing left to do', async () => {
    const calls = libraryApi()
    const { user } = renderApp('/')
    await shown('2024-08-0')
    await user.keyboard('{Control>}a{/Control}')
    await screen.findByText(count(TOTAL))
    const all = within(await bar()).getByRole('button', { name: m.selection_all() })
    act(() => all.focus())
    expect(document.activeElement).toBe(all)

    await user.keyboard('?')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(document.activeElement).toBe(all))
    await user.keyboard('f')
    await waitFor(() => expect(commandsIn(calls).map(({ type }) => type)).toContain('setFavourite'))
    await user.keyboard('{Escape}')
    noBar()
  })

  it('keeps only the months in view up to date once nothing is selected any more', async () => {
    const calls = libraryApi()
    const { user } = renderApp('/')
    await shown('2024-08-0')
    await user.keyboard('{Control>}a{/Control}')
    await screen.findByText(count(TOTAL))
    await user.keyboard('{Escape}')

    const tile = await shown('2024-08-0')
    if (tile instanceof HTMLElement) tile.focus()
    const before = calls.length
    await user.keyboard('f')
    await waitFor(() => expect(monthsAsked(calls.slice(before))).toContain('2024-08'))
    expect(monthsAsked(calls.slice(before))).not.toContain('2024-01')
  })

  it('picks nothing and says so when a month cannot be loaded, and tries it again the next time', async () => {
    let broken = true
    libraryApi({
      [`GET ${OLDEST}`]: () => (broken ? apiError(400, 'invalid_month') : json(200, assetsOf('2024-01'))),
    })
    const { user } = renderApp('/')
    await shown('2024-08-0')

    await user.keyboard('{Control>}a{/Control}')
    expect(await screen.findByText(m.selection_all_failed())).toBeTruthy()
    noBar()

    broken = false
    await user.keyboard('{Control>}a{/Control}')
    expect(await screen.findByText(count(TOTAL))).toBeTruthy()
  })

  it('leaves the key to fields, dialogs and marked text', async () => {
    libraryApi()
    const { user } = renderApp('/')
    await shown('2024-08-0')
    const press = (target: Element) => fireEvent.keyDown(target, { key: 'a', ctrlKey: true })

    expect(press(screen.getByRole('searchbox'))).toBe(true)
    await user.keyboard('?')
    const dialog = await screen.findByRole('dialog', { name: m.shortcuts_title() })
    expect(within(dialog).getByText(m.selection_all())).toBeTruthy()
    expect(press(dialog)).toBe(true)
    expect(press(document.body)).toBe(true)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

    document.getSelection()?.selectAllChildren(screen.getAllByRole('heading')[0] ?? document.body)
    expect(press(document.body)).toBe(true)
    noBar()

    // What the same key marked in the dialog before does not stand in the way.
    document.getSelection()?.selectAllChildren(document.body)
    expect(press(document.body)).toBe(false)
    await bar()
    expect(document.getSelection()?.isCollapsed).toBe(true)
  })

  it('loads the pages of a list to its end, from the bar as well', async () => {
    const page = (from: number, length: number) =>
      Array.from({ length }, (_, index) => ({
        asset: summary(entry(`t${from + index}`, '2024-05', 1), { trashedAt: '2026-12-01T00:00:00Z' }),
        daysLeft: 9,
        expiresAt: '2026-12-31T00:00:00Z',
        trashedBy: { id: me.id, name: me.name },
      }))
    const calls = libraryApi({
      'GET /api/trash?offset=0&limit=200': () => json(200, { assets: page(0, 200), hasMore: true }),
      'GET /api/trash?offset=200&limit=200': () => json(200, { assets: page(200, 200), hasMore: true }),
      'GET /api/trash?offset=400&limit=200': () => json(200, { assets: page(400, 7), hasMore: false }),
    })
    const { user } = renderApp('/trash')
    const first = await shown('t0')
    await user.click(within(first.parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
    await user.click(within(await bar()).getByRole('button', { name: m.selection_all() }))

    expect(await screen.findByText(count(407))).toBeTruthy()
    await user.click(within(await bar()).getByRole('button', { name: m.trash_restore() }))
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([{ type: 'restore', assetIds: page(0, 407).map(({ asset }) => asset.id) }]),
    )
  })

  it('picks nothing of a list whose next page cannot be loaded', async () => {
    libraryApi({
      'GET /api/trash?offset=0&limit=200': () =>
        json(200, {
          assets: Array.from({ length: 200 }, (_, index) => ({
            asset: summary(entry(`t${index}`, '2024-05', 1), { trashedAt: '2026-12-01T00:00:00Z' }),
            daysLeft: 9,
            expiresAt: '2026-12-31T00:00:00Z',
            trashedBy: { id: me.id, name: me.name },
          })),
          hasMore: true,
        }),
      'GET /api/trash?offset=200&limit=200': () => apiError(400, 'invalid_page'),
    })
    const { user } = renderApp('/trash')
    await shown('t0')

    await user.keyboard('{Control>}a{/Control}')
    expect(await screen.findByRole('button', { name: m.error_retry() })).toBeTruthy()
    noBar()
  })
})
