import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { GuestBatch, GuestFile, GuestFilePage } from '@/lib/api/schema.gen'
import { formatDate } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, noGuests, renderApp, shellApi } from '@/test/app'
import { withWindowLayout } from '@/test/layout'
import { personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const batch = (id: string, guestName: string, extra: Partial<GuestBatch> = {}): GuestBatch => ({
  id,
  guestName,
  createdAt: '2026-12-20T18:00:00Z',
  album: { id: '01890a5d-ac96-774b-bcce-b302099a8100', name: 'Wedding' },
  linkLabel: 'Table cards',
  ...extra,
})
const file = (id: string, batchId: string, extra: Partial<GuestFile> = {}): GuestFile => ({
  id,
  batchId,
  filename: `${id}.jpg`,
  bytes: 1000,
  state: 'ready',
  kind: 'image',
  width: 3000,
  height: 2000,
  sentAt: '2026-12-20T18:00:00Z',
  deletedAt: '2027-02-18T18:00:00Z',
  ...extra,
})

const lena = batch('lena', 'Lena')
const ole = batch('ole', '<img src=x>', { album: null, linkLabel: null })
const files = [
  file('l1', 'lena'),
  file('l2', 'lena', { duplicate: { assetId: 'mine', exact: true, trashed: false } }),
  file('o1', 'ole', { state: 'checking', kind: null, width: null, height: null }),
  file('o2', 'ole', { state: 'unreadable', kind: null, width: null, height: null }),
  file('o3', 'ole', { duplicate: { assetId: 'gone', exact: false, trashed: true } }),
]

/** A server that keeps the files it has not been told about, waiting or refused. */
function guestsApi(start: GuestFile[], overrides: Parameters<typeof mockApi>[0] = {}) {
  let list = start
  const page = (): GuestFilePage => ({
    ...noGuests,
    enabled: true,
    waiting: list.filter((entry) => !entry.refusedAt).length,
    refused: list.filter((entry) => entry.refusedAt).length,
  })
  const answer = (refused: boolean) =>
    json(200, { ...page(), files: list.filter((entry) => Boolean(entry.refusedAt) === refused), batches: [lena, ole] })
  const idsOf = (body: unknown): string[] =>
    typeof body === 'object' && body !== null && 'fileIds' in body && Array.isArray(body.fileIds)
      ? body.fileIds.map(String)
      : []
  const change = (body: unknown, to: (entry: GuestFile) => GuestFile[]) => {
    const ids = new Set(idsOf(body))
    list = list.flatMap((entry) => (ids.has(entry.id) ? to(entry) : [entry]))
    return empty()
  }
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/guest-files?limit=1': () => json(200, page()),
    'GET /api/guest-files?show=waiting&offset=0&limit=200': () => answer(false),
    'GET /api/guest-files?show=refused&offset=0&limit=200': () => answer(true),
    'POST /api/guest-files/accept': ({ body }) => {
      change(body, () => [])
      return json(200, { assetIds: idsOf(body) })
    },
    'POST /api/guest-files/refuse': ({ body }) =>
      change(body, (entry) => [{ ...entry, refusedAt: '2026-12-23T10:00:00Z', deletedAt: '2026-12-30T10:00:00Z' }]),
    'POST /api/guest-files/restore': ({ body }) => change(body, (entry) => [{ ...entry, refusedAt: null }]),
    'POST /api/guest-files/delete': ({ body }) => change(body, () => []),
    ...overrides,
  })
}

type User = ReturnType<typeof renderApp>['user']
const findTile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)
const tile = (id: string) => waitFor(() => findTile(id) ?? Promise.reject(new Error(id)))
const pick = async (user: User, id: string) =>
  user.click(within((await tile(id)).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
const action = async (name: string) =>
  within(await screen.findByRole('toolbar', { name: m.selection_label() })).getByRole('button', { name })
const decisions = (calls: ReturnType<typeof mockApi>) =>
  calls.filter((call) => call.method === 'POST').map((call) => [call.path.split('/').at(-1), call.body])

describe('what guests sent', () => {
  it('stands apart by guest, with the link, the album and the day it goes', async () => {
    guestsApi(files)
    renderApp('/guest-photos')

    const names = await screen.findAllByRole('heading', { level: 2 })
    expect(names.map((name) => name.textContent)).toEqual([
      m.guest_named({ name: 'Lena' }),
      m.guest_named({ name: '<img src=x>' }),
    ])
    expect(document.querySelector('img[src="x"]')).toBeNull()
    expect(
      screen.getByText(`${m.guests_for_album({ album: 'Wedding' })} · ${m.guests_through({ link: 'Table cards' })}`),
    ).toBeTruthy()
    expect(screen.getByText(m.guests_album_gone())).toBeTruthy()
    expect(
      screen.getAllByText(new RegExp(m.guests_deleted_on({ date: formatDate('2027-02-18T18:00:00Z') }))),
    ).toHaveLength(2)

    expect((await tile('l1')).querySelector('img')?.getAttribute('src')).toBe('/api/guest-files/l1/thumbnail')
    expect((await tile('l2')).getAttribute('aria-label')).toContain(m.guests_duplicate())
    expect((await tile('o1')).getAttribute('aria-label')).toContain(m.guests_checking())
    expect((await tile('o1')).querySelector('img')).toBeNull()
    expect((await tile('o2')).getAttribute('aria-label')).toContain(m.guests_unreadable())
    expect((await tile('o3')).getAttribute('aria-label')).toContain(m.guests_similar_trashed())
  })

  it('is counted in the sidebar, which has no entry while guests never add anything', async () => {
    guestsApi(files)
    const first = renderApp('/guest-photos')
    const name = `${m.nav_guests()}${m.nav_waiting({ shown: '5' })}`
    expect(
      await screen.findByRole('link', { name: (label) => label.replaceAll(' ', '') === name.replaceAll(' ', '') }),
    ).toBeTruthy()
    expect(first.router.state.location.pathname).toBe('/guest-photos')
  })

  it('has no entry in the sidebar while the server takes nothing and nothing is left', async () => {
    guestsApi([], { 'GET /api/guest-files?limit=1': () => json(200, noGuests) })
    renderApp('/guest-photos')
    expect(await screen.findByText(m.guests_empty_title())).toBeTruthy()
    expect(screen.getByText(m.guests_disabled())).toBeTruthy()
    expect(screen.queryByRole('link', { name: m.nav_guests() })).toBeNull()
  })

  it('is accepted by selection, all of one guest at once', async () => {
    const calls = guestsApi(files)
    const { user } = renderApp('/guest-photos')
    await user.click(
      await screen.findByRole('button', { name: m.guests_pick_all_label({ name: m.guest_named({ name: 'Lena' }) }) }),
    )
    await user.click(await action(m.guests_accept()))

    expect(await screen.findByText(m.guests_accepted({ count: 2, shown: '2', album: 'Wedding' }))).toBeTruthy()
    expect(decisions(calls)).toEqual([['accept', { fileIds: ['l1', 'l2'] }]])
    await waitFor(() => expect(findTile('l1')).toBeNull())
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()
  })

  it('is accepted only as far as the server has checked it', async () => {
    const calls = guestsApi(files)
    const { user } = renderApp('/guest-photos')
    await pick(user, 'o1')
    expect((await action(m.guests_accept())).getAttribute('aria-disabled')).toBe('true')
    await user.keyboard('a')
    expect(decisions(calls)).toEqual([])

    await pick(user, 'o3')
    await user.keyboard('a')
    expect(await screen.findByText(m.guests_accepted_library({ count: 1, shown: '1' }))).toBeTruthy()
    expect(decisions(calls)).toEqual([['accept', { fileIds: ['o3'] }]])
    expect(await tile('o1')).toBeTruthy()
  })

  it('is refused with the keyboard and comes back when undone', async () => {
    const calls = guestsApi(files)
    const { user } = renderApp('/guest-photos')
    await pick(user, 'l1')
    await user.keyboard('{Delete}')
    expect(await screen.findByText(m.guests_refused({ count: 1, shown: '1' }))).toBeTruthy()
    await waitFor(() => expect(findTile('l1')).toBeNull())

    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    expect(await tile('l1')).toBeTruthy()
    expect(decisions(calls)).toEqual([
      ['refuse', { fileIds: ['l1'] }],
      ['restore', { fileIds: ['l1'] }],
    ])
  })

  it('has no slideshow, not even by its key', async () => {
    guestsApi(files)
    const { user } = renderApp('/guest-photos')
    const first = await tile('l1')
    act(() => first.focus())
    expect(document.activeElement).toBe(first)
    await user.keyboard('s')
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(findTile('l1')).not.toBeNull()
  })

  it('stays when the server refuses the decision', async () => {
    guestsApi(files, { 'POST /api/guest-files/accept': () => apiError(507, 'insufficient_storage') })
    const { user } = renderApp('/guest-photos')
    await pick(user, 'l1')
    await user.click(await action(m.guests_accept()))
    expect(await screen.findByText(m.error_insufficient_storage())).toBeTruthy()
    expect(findTile('l1')).toBeTruthy()
    expect(await action(m.guests_accept())).toBeTruthy()
  })

  it('has a context menu on a picture and on a guest', async () => {
    const calls = guestsApi(files)
    const { user } = renderApp('/guest-photos')
    fireEvent.contextMenu(await tile('l1'))
    const items = await screen.findAllByRole('menuitem')
    expect(items.map((item) => item.textContent)).toEqual([
      expect.stringContaining(m.guests_accept()),
      expect.stringContaining(m.guests_refuse()),
    ])
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())

    fireEvent.contextMenu(screen.getByText(m.guest_named({ name: 'Lena' })))
    await user.click(await screen.findByRole('menuitem', { name: new RegExp(m.guests_refuse()) }))
    await waitFor(() => expect(decisions(calls)).toEqual([['refuse', { fileIds: ['l1', 'l2'] }]]))
  })
})

describe('the viewer over what guests sent', () => {
  it('fits with 0 and goes close up with Z in the viewer', async () => {
    guestsApi(files.slice(0, 1))
    withWindowLayout()
    const { user } = renderApp('/guest-photos/l1')
    const viewer = await screen.findByRole('dialog')
    const zoomed = () => viewer.querySelector('[data-viewer-stage]')?.hasAttribute('data-zoomed')
    await waitFor(() => expect(viewer.querySelector('[data-viewer-zoom]')).toBeTruthy())
    await user.keyboard('z')
    expect(zoomed()).toBe(true)
    await user.keyboard('0')
    expect(zoomed()).toBe(false)
  })

  it('goes on to the next after a decision and closes after the last', async () => {
    const calls = guestsApi(files.slice(0, 2))
    const { router, user } = renderApp('/guest-photos')
    await user.click(await tile('l1'))
    await waitFor(() => expect(router.state.location.pathname).toBe('/guest-photos/l1'))
    const viewer = await screen.findByRole('dialog')
    expect(viewer.textContent).toContain(m.guest_named({ name: 'Lena' }))

    await user.keyboard('a')
    await waitFor(() => expect(router.state.location.pathname).toBe('/guest-photos/l2'))
    expect(await within(await screen.findByRole('dialog')).findByText(m.guests_duplicate())).toBeTruthy()
    await user.keyboard('{Delete}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/guest-photos'))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(await screen.findByText(m.guests_empty_title())).toBeTruthy()
    expect(decisions(calls)).toEqual([
      ['accept', { fileIds: ['l1'] }],
      ['refuse', { fileIds: ['l2'] }],
    ])
  })

  it('goes back to the list from an address that is decided about already', async () => {
    guestsApi(files)
    const { router } = renderApp('/guest-photos/decided')
    await tile('l1')
    await waitFor(() => expect(router.state.location.pathname).toBe('/guest-photos'))
  })

  it('says of a video this browser cannot play what becomes of it', async () => {
    guestsApi([file('clip', 'lena', { kind: 'video', durationMs: 5000 })])
    renderApp('/guest-photos/clip')
    const viewer = await screen.findByRole('dialog')
    const video = await waitFor(() => viewer.querySelector('video') ?? Promise.reject(new Error('video')))
    expect(video.getAttribute('src')).toContain('/api/guest-files/clip/video')
    fireEvent.error(video)
    expect(within(viewer).getByRole('alert').textContent).toBe(m.guests_video_unplayable())
  })
})

describe('what was refused', () => {
  const refused = files.slice(0, 2).map((entry) => ({ ...entry, refusedAt: '2026-12-23T10:00:00Z' }))

  it('can be put back until it goes', async () => {
    const calls = guestsApi([...refused, file('l3', 'lena')])
    const { router, user } = renderApp('/guest-photos')
    await user.click(await screen.findByRole('button', { name: new RegExp(m.guests_refused_tab()) }))
    expect(router.state.location.search).toEqual({ show: 'refused' })
    expect((await tile('l1')).getAttribute('aria-label')).toContain(
      m.guests_deleted_on({ date: formatDate('2027-02-18T18:00:00Z') }),
    )
    await pick(user, 'l1')
    await user.click(await action(m.guests_restore()))
    expect(await screen.findByText(m.guests_restored({ count: 1, shown: '1' }))).toBeTruthy()
    expect(decisions(calls)).toEqual([['restore', { fileIds: ['l1'] }]])
    await waitFor(() => expect(findTile('l1')).toBeNull())
  })

  it('is deleted for good only once confirmed', async () => {
    const calls = guestsApi(refused)
    const { user } = renderApp('/guest-photos?show=refused')
    await pick(user, 'l1')
    await user.click(await action(m.menu_delete_permanently()))
    const dialog = await screen.findByRole('alertdialog', { name: m.guests_delete_title({ count: 1, shown: '1' }) })
    expect(decisions(calls)).toEqual([])
    await user.click(within(dialog).getByRole('button', { name: m.menu_delete_permanently() }))

    expect(await screen.findByText(m.guests_deleted({ count: 1, shown: '1' }))).toBeTruthy()
    expect(decisions(calls)).toEqual([['delete', { fileIds: ['l1'] }]])
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
  })
})
