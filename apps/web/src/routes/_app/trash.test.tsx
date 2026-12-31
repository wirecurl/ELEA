import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { TrashedAsset } from '@/lib/api/schema.gen'
import { ASSETS_TYPE } from '@/lib/asset-drag'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { ben, entry, personal, shared, summary, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const trashed = (
  id: string,
  daysLeft: number,
  extra: Partial<Parameters<typeof entry>[3]> = {},
  by = { id: me.id, name: me.name },
): TrashedAsset => ({
  asset: summary(entry(id, '2024-05', 1, { favourite: true, ...extra }), { trashedAt: '2026-12-01T00:00:00Z' }),
  daysLeft,
  expiresAt: '2026-12-31T00:00:00Z',
  trashedBy: by,
})

const mine = trashed('mine', 12)
const due = trashed('due', 0, { libraryId: shared.id }, ben)
const bens = trashed('bens', 3, { libraryId: shared.id, contributorId: ben.id }, ben)

function trashApi(assets: TrashedAsset[], overrides: Record<string, Parameters<typeof mockApi>[0][string]> = {}) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/trash?offset=0&limit=200': () => json(200, { assets, hasMore: false }),
    'POST /api/commands': applied,
    ...overrides,
  })
}

const tile = (id: string) =>
  waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject(new Error(id)))
const pick = async (user: ReturnType<typeof renderApp>['user'], id: string) =>
  user.click(within((await tile(id)).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
const action = async (name: string) =>
  within(await screen.findByRole('toolbar', { name: m.selection_label() })).getByRole('button', { name })

describe('trash', () => {
  it('shows the days each asset has left and who else deleted it', async () => {
    trashApi([mine, due, bens])
    renderApp('/trash')

    expect((await tile('mine')).getAttribute('aria-label')).toContain(m.trash_days_left({ count: 12, shown: '12' }))
    expect((await tile('mine')).getAttribute('aria-label')).not.toContain(m.trash_deleted_by({ name: me.name }))
    expect((await tile('mine')).getAttribute('aria-label')).not.toContain(m.tile_favourite())
    expect(screen.getByText(`${m.trash_due()} · ${m.trash_deleted_by({ name: ben.name })}`)).toBeTruthy()
    expect(
      screen.getByText(`${m.trash_days_left({ count: 3, shown: '3' })} · ${m.trash_deleted_by({ name: ben.name })}`),
    ).toBeTruthy()
  })

  it('says that nothing gets stars there, on a selection and on the focused tile', async () => {
    const calls = trashApi([mine])
    const { user } = renderApp('/trash')
    const focused = await tile('mine')
    act(() => focused.focus())
    await user.keyboard('3')
    expect(await screen.findByText(m.stars_trashed())).toBeTruthy()
    await pick(user, 'mine')
    await user.keyboard('0')
    await waitFor(() => expect(screen.getAllByText(m.stars_trashed())).toHaveLength(2))
    expect(commandsIn(calls)).toEqual([])
  })

  it('is emptied after saying how much goes and what stays', async () => {
    const calls = trashApi([mine, due, bens])
    const { user } = renderApp('/trash')

    await user.click(await screen.findByRole('button', { name: m.trash_clear() }))
    const dialog = await screen.findByRole('alertdialog', { name: m.trash_clear_title() })
    const text = [
      m.trash_clear_description({ count: 2, shown: '2' }),
      m.trash_clear_kept({ count: 1, shown: '1' }),
    ].join(' ')
    expect(await within(dialog).findByText(text)).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
    await user.click(within(dialog).getByRole('button', { name: m.trash_delete() }))

    expect(await screen.findByText(m.trash_deleted({ count: 2, shown: '2' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'deletePermanently', assetIds: ['mine', 'due'] }])
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
  })

  it('is emptied from the sidebar, all pages of it', async () => {
    const calls = trashApi([], {
      'GET /api/trash?offset=0&limit=200': () => json(200, { assets: [mine], hasMore: true }),
      'GET /api/trash?offset=200&limit=200': () => json(200, { assets: [due], hasMore: false }),
      'GET /api/duplicates?offset=0&limit=50': () => json(200, { groups: [], hasMore: false, trashDays: 30 }),
    })
    const { user } = renderApp('/duplicates')

    await user.pointer({ keys: '[MouseRight]', target: await screen.findByRole('link', { name: m.nav_trash() }) })
    await user.click(await screen.findByRole('menuitem', { name: m.trash_clear() }))
    const dialog = await screen.findByRole('alertdialog', { name: m.trash_clear_title() })
    await within(dialog).findByText(m.trash_clear_description({ count: 2, shown: '2' }))
    await user.click(within(dialog).getByRole('button', { name: m.trash_delete() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'deletePermanently', assetIds: ['mine', 'due'] }]))
  })

  it('is not emptied without an answer, with nothing in it or while it cannot be read', async () => {
    let answer = () => json(200, { assets: [bens], hasMore: false })
    const calls = trashApi([], {
      'GET /api/trash?offset=0&limit=200': () => answer(),
      'GET /api/duplicates?offset=0&limit=50': () => json(200, { groups: [], hasMore: false, trashDays: 30 }),
    })
    const { user } = renderApp('/duplicates')
    const ask = async () => {
      await user.pointer({ keys: '[MouseRight]', target: await screen.findByRole('link', { name: m.nav_trash() }) })
      await user.click(await screen.findByRole('menuitem', { name: m.trash_clear() }))
    }
    const gone = () => waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())

    await ask()
    expect(await screen.findByText(m.trash_delete_forbidden())).toBeTruthy()
    await gone()
    answer = () => json(200, { assets: [], hasMore: false })
    await ask()
    expect(await screen.findByText(m.trash_empty_title())).toBeTruthy()
    await gone()
    answer = () => json(200, { assets: [mine], hasMore: false })
    await ask()
    const dialog = await screen.findByRole('alertdialog')
    await within(dialog).findByText(m.trash_clear_description({ count: 1, shown: '1' }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_cancel() }))
    await gone()
    answer = () => apiError(403, 'forbidden')
    await ask()
    await gone()
    expect(commandsIn(calls)).toEqual([])
  }, 10_000)

  it('restores picked assets', async () => {
    const calls = trashApi([mine, due])
    const { user } = renderApp('/trash')

    await pick(user, 'mine')
    await user.click(await tile('due'))
    await user.click(await action(m.trash_restore()))

    expect(await screen.findByText(m.trash_restored({ count: 2, shown: '2' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'restore', assetIds: ['mine', 'due'] }])
  })

  it('deletes for good only after asking, and only what the user may delete', async () => {
    const calls = trashApi([mine, bens])
    const { user } = renderApp('/trash')

    await pick(user, 'bens')
    const blocked = await action(m.trash_delete())
    expect(blocked.getAttribute('aria-disabled')).toBe('true')
    expect(blocked.getAttribute('aria-description')).toBe(m.trash_delete_forbidden())
    await user.click(blocked)
    expect(screen.queryByRole('alertdialog')).toBeNull()

    await user.click(await tile('bens'))
    await pick(user, 'mine')
    await user.click(await action(m.trash_delete()))
    const confirm = await screen.findByRole('alertdialog')
    expect(within(confirm).getByText(m.trash_delete_title({ count: 1, shown: '1' }))).toBeTruthy()
    await user.click(within(confirm).getByRole('button', { name: m.trash_delete() }))

    expect(await screen.findByText(m.trash_deleted({ count: 1, shown: '1' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'deletePermanently', assetIds: ['mine'] }])
  })

  it('deletes for good with Enter, but not with one still held from before', async () => {
    const calls = trashApi([mine])
    const { user } = renderApp('/trash')

    await pick(user, 'mine')
    await user.click(await action(m.trash_delete()))
    const confirm = within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.trash_delete() })
    await waitFor(() => expect(document.activeElement).toBe(confirm))
    // Browsers click a button on every repeat that is not prevented.
    expect(fireEvent.keyDown(confirm, { key: 'Enter', repeat: true })).toBe(false)
    expect(commandsIn(calls)).toEqual([])

    await user.keyboard('{Enter}')
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'deletePermanently', assetIds: ['mine'] }]))
  })

  it('goes on from the next tile once one is deleted for good', async () => {
    const left = [mine, due]
    trashApi([], {
      'GET /api/trash?offset=0&limit=200': () => json(200, { assets: left, hasMore: false }),
      'POST /api/commands': (call) => {
        left.shift()
        return applied(call)
      },
    })
    const { user } = renderApp('/trash')

    await pick(user, 'mine')
    await user.click(await action(m.trash_delete()))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.trash_delete() }))
    await waitFor(() => expect(document.querySelector('[data-asset-id="mine"]')).toBeNull())
    const next = await tile('due')
    await waitFor(() => expect(document.activeElement).toBe(next))
  })

  it('keeps the dialog open with the reason when the server refuses', async () => {
    trashApi([mine], { 'POST /api/commands': () => apiError(403, 'delete_forbidden') })
    const { user } = renderApp('/trash')

    await pick(user, 'mine')
    await user.click(await action(m.trash_delete()))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.trash_delete() }))

    expect(await screen.findByText(m.error_delete_forbidden())).toBeTruthy()
    expect(screen.getByRole('alertdialog')).toBeTruthy()
  })

  it('lets no tile be dragged onto an album', async () => {
    trashApi([mine])
    renderApp('/trash')
    const transfer = new DataTransfer()

    fireEvent.pointerDown(await tile('mine'), { pointerType: 'mouse' })
    fireEvent.dragStart(await tile('mine'), { dataTransfer: transfer })

    expect(transfer.types).not.toContain(ASSETS_TYPE)
  })

  describe('the context menu of a tile', () => {
    const menuItem = async (name: string | RegExp) =>
      within(await screen.findByRole('menu')).findByRole('menuitem', { name })

    it('restores the tile alone when it is not picked, and leaves the selection', async () => {
      const calls = trashApi([mine, due])
      const { user } = renderApp('/trash')
      await pick(user, 'mine')

      await user.pointer({ keys: '[MouseRight]', target: await tile('due') })
      expect(within(screen.getByRole('menu')).queryByText(m.selection_count({ shown: '1' }))).toBeNull()
      await user.click(await menuItem(m.trash_restore()))

      expect(await screen.findByText(m.trash_restored({ count: 1, shown: '1' }))).toBeTruthy()
      expect(commandsIn(calls)).toEqual([{ type: 'restore', assetIds: ['due'] }])
      expect(await action(m.trash_restore())).toBeTruthy()
    })

    it('deletes the selection for good only after asking, then clears it', async () => {
      const calls = trashApi([mine, due])
      const { user } = renderApp('/trash')
      await pick(user, 'mine')
      await user.click(await tile('due'))

      await user.pointer({ keys: '[MouseRight]', target: await tile('due') })
      expect(within(screen.getByRole('menu')).getByText(m.selection_count({ shown: '2' }))).toBeTruthy()
      await user.click(await menuItem(m.menu_delete_permanently()))
      const confirm = await screen.findByRole('alertdialog')
      expect(within(confirm).getByText(m.trash_delete_title({ count: 2, shown: '2' }))).toBeTruthy()
      expect(commandsIn(calls)).toEqual([])
      await user.click(within(confirm).getByRole('button', { name: m.trash_delete() }))

      expect(await screen.findByText(m.trash_deleted({ count: 2, shown: '2' }))).toBeTruthy()
      expect(commandsIn(calls)).toEqual([{ type: 'deletePermanently', assetIds: ['mine', 'due'] }])
      await waitFor(() => expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull())
    })

    it('says why an asset of someone else cannot be deleted for good', async () => {
      const calls = trashApi([bens])
      const { user } = renderApp('/trash')

      await user.pointer({ keys: '[MouseRight]', target: await tile('bens') })
      const blocked = await menuItem(new RegExp(m.menu_delete_permanently()))
      expect(blocked.getAttribute('aria-disabled')).toBe('true')
      expect(blocked.textContent).toContain(m.trash_delete_forbidden())
      await user.click(blocked)

      expect(screen.queryByRole('alertdialog')).toBeNull()
      expect(commandsIn(calls)).toEqual([])
    })
  })
})
