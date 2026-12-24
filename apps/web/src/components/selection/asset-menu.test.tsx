import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ASSETS_TYPE } from '@/lib/asset-drag'
import { m } from '@/paraglide/messages'
import { albumOf } from '@/test/albums'
import { apiError, applied, commandOf, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const june = [entry('a', '2024-06', 20), entry('b', '2024-06', 10), entry('c', '2024-06', 5)]
const lake = albumOf({
  id: '01890a5d-ac96-774b-bcce-b302099a8100',
  name: 'Lake',
  createdAt: '2026-02-01T00:00:00Z',
})

function gridApi(overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/albums': () => json(200, [lake]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 3)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, june),
    ...Object.fromEntries(june.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    'POST /api/commands': applied,
    ...overrides,
  })
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? document.body
const circle = (id: string) =>
  within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() })
const bar = () => screen.findByRole('toolbar', { name: m.selection_label() })
const menu = () => screen.findByRole('menu')
const item = async (name: string) => within(await menu()).findByRole('menuitem', { name })

async function ready() {
  const rendered = renderApp('/')
  await waitFor(() => expect(document.querySelector('[data-asset-id="c"]')).toBeTruthy())
  return rendered
}

async function rightClick(user: Awaited<ReturnType<typeof ready>>['user'], target: Element) {
  await user.pointer({ keys: '[MouseRight]', target })
}

describe('the context menu of a tile', () => {
  it('acts on an unselected tile alone and leaves the selection alone', async () => {
    const calls = gridApi()
    const { user } = await ready()
    await user.click(circle('a'))
    await user.click(circle('b'))

    await rightClick(user, tile('c'))
    expect(within(await menu()).queryByText(m.selection_count({ shown: '2' }))).toBeNull()
    await user.click(await item(m.action_favourite()))

    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'setFavourite', assetIds: ['c'], favourite: true }]))
    expect(within(await bar()).getByText(m.selection_count({ shown: '2' }))).toBeTruthy()
  })

  it('acts on the whole selection from a selected tile, and clears it after taking the assets away', async () => {
    const calls = gridApi()
    const { user } = await ready()
    await user.click(circle('a'))
    await user.click(circle('b'))

    await rightClick(user, tile('b'))
    expect(within(await menu()).getByText(m.selection_count({ shown: '2' }))).toBeTruthy()
    await user.click(await item(m.action_archive()))

    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([{ type: 'setArchived', assetIds: ['a', 'b'], archived: true }]),
    )
    await waitFor(() => expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull())
  })

  it('asks before moving to the trash', async () => {
    const calls = gridApi()
    const { user } = await ready()

    await rightClick(user, tile('a'))
    await user.click(await item(m.menu_trash()))
    const dialog = await screen.findByRole('alertdialog')
    expect(commandsIn(calls)).toEqual([])

    await user.click(within(dialog).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(commandsIn(calls)).toEqual([])

    await rightClick(user, tile('a'))
    await user.click(await item(m.menu_trash()))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['a'] }]))
  })

  it('trashes the asset the dialog named even when a live update took it from the view meanwhile', async () => {
    let shown = june
    const calls = gridApi({
      'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', shown.length)]),
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, shown),
    })
    const { user } = await ready()
    act(() => FakeEventSource.opened[0]?.change(1))

    await rightClick(user, tile('b'))
    await user.click(await item(m.menu_trash()))
    const dialog = await screen.findByRole('alertdialog')
    shown = june.filter((asset) => asset.id !== 'b')
    act(() => FakeEventSource.opened[0]?.change(2))
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeNull())

    expect(within(dialog).getByText(m.trash_confirm_title({ count: 1, shown: '1' }))).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.action_trash() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['b'] }]))
  })

  it('adds to an album from the submenu, and opens the asset', async () => {
    const calls = gridApi()
    const { router, user } = await ready()

    await rightClick(user, tile('b'))
    await user.click(await item(m.action_add_to_album()))
    await screen.findByRole('menuitem', { name: lake.name })
    await user.keyboard('{ArrowRight}{Enter}')
    expect(await screen.findByText(m.album_added({ album: lake.name }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'addToAlbum', albumId: lake.id, assetIds: ['b'] }])

    await rightClick(user, tile('b'))
    await user.click(await item(m.menu_open()))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
  })

  it('opens with the context menu key and Shift+F10 on the focused tile', async () => {
    gridApi()
    const { user } = await ready()

    tile('b').focus()
    await user.keyboard('{ContextMenu}')
    expect(await item(m.menu_open())).toBeTruthy()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())

    tile('b').focus()
    await user.keyboard('{Shift>}{F10}{/Shift}')
    expect(await item(m.menu_open())).toBeTruthy()
  })

  it('has its keys on the focused tile, until something is picked', async () => {
    const calls = gridApi()
    const { user } = await ready()

    tile('b').focus()
    await user.keyboard('f')
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'setFavourite', assetIds: ['b'], favourite: true }]))
    expect(screen.queryByRole('menu')).toBeNull()
    await user.keyboard('{Delete}')
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(document.activeElement).toBe(tile('b')))

    await user.click(circle('a'))
    tile('b').focus()
    await user.keyboard('f')
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    expect(commandsIn(calls)[1]).toEqual({ type: 'setFavourite', assetIds: ['a'], favourite: true })
  })

  it('opens one menu on a long press, also where the browser sends its own context menu, and keeps the lift from opening the asset', async () => {
    gridApi()
    const { router, user } = await ready()
    const touch = { clientX: 10, clientY: 10 }

    fireEvent.touchStart(tile('b'), { touches: [touch] })
    await act(() => new Promise((resolve) => setTimeout(resolve, 600)))
    expect(await item(m.menu_open())).toBeTruthy()
    // Android sends its context menu event while the finger is still down, and a click when it lifts.
    fireEvent.contextMenu(tile('b'), touch)
    fireEvent.touchEnd(tile('b'), { changedTouches: [touch] })
    fireEvent.click(tile('b'), touch)

    expect(screen.getAllByRole('menu')).toHaveLength(1)
    expect(router.state.location.pathname).toBe('/')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.click(tile('b'))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
  })

  it('acts on the first tap in the menu after a long press whose lift sent no click', async () => {
    gridApi()
    const { router } = await ready()
    const touch = { clientX: 10, clientY: 10 }

    fireEvent.touchStart(tile('b'), { touches: [touch] })
    await act(() => new Promise((resolve) => setTimeout(resolve, 600)))
    fireEvent.touchEnd(tile('b'), { changedTouches: [touch] })
    const open = await item(m.menu_open())
    fireEvent.pointerDown(open)
    fireEvent.click(open)

    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
  })

  it('gives the focus back to the tile when the menu closes, and to the next tile once the action took it away', async () => {
    const trashed = new Set<string>()
    const left = () => june.filter((asset) => !trashed.has(asset.id))
    gridApi({
      'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', left().length)]),
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, left()),
      'POST /api/commands': (call) => {
        const command = commandOf(call).command
        if (command.type === 'trash') for (const id of command.assetIds) trashed.add(id)
        return applied(call)
      },
    })
    const { user } = await ready()

    tile('b').focus()
    await user.keyboard('{Shift>}{F10}{/Shift}')
    await menu()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(document.activeElement).toBe(tile('b')))

    await user.keyboard('{Shift>}{F10}{/Shift}')
    await user.click(await item(m.menu_trash()))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() }))
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeNull())

    await waitFor(() => expect(document.activeElement).toBe(tile('c')))
    await user.keyboard('{ArrowLeft}')
    expect(document.activeElement).toBe(tile('a'))
  })

  it('leaves the browser its own menu and the text selection outside the tiles', async () => {
    gridApi()
    await ready()
    const heading = screen.getByRole('heading', { level: 2 })

    expect(heading.closest('.select-none')).toBeNull()
    expect(tile('a').classList.contains('select-none')).toBe(true)
    expect(fireEvent.contextMenu(heading)).toBe(true)
    expect(fireEvent.contextMenu(tile('a'))).toBe(false)
    expect(await menu()).toBeTruthy()
  })
})

describe('dragging tiles onto an album', () => {
  const dragged = (target: Element) => {
    const transfer = new DataTransfer()
    fireEvent.pointerDown(target, { pointerType: 'mouse' })
    fireEvent.dragStart(target, { dataTransfer: transfer })
    return transfer
  }
  const sidebarAlbum = () => screen.findByRole('link', { name: lake.name })

  it('adds the selection when a selected tile is dropped on an album, in one command', async () => {
    const calls = gridApi()
    const { user } = await ready()
    await user.click(circle('a'))
    await user.click(circle('c'))

    const transfer = dragged(tile('c'))
    expect(JSON.parse(transfer.getData(ASSETS_TYPE))).toEqual(['a', 'c'])
    const album = await sidebarAlbum()
    fireEvent.dragEnter(album, { dataTransfer: transfer })
    expect(album.classList).toContain('ring-2')
    fireEvent.dragOver(album, { dataTransfer: transfer })
    fireEvent.drop(album, { dataTransfer: transfer })

    expect(await screen.findByText(m.album_added({ album: lake.name }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'addToAlbum', albumId: lake.id, assetIds: ['a', 'c'] }])
    expect(album.classList).not.toContain('ring-2')
    expect(within(await bar()).getByText(m.selection_count({ shown: '2' }))).toBeTruthy()
  })

  it('carries an unselected tile alone', async () => {
    gridApi()
    const { user } = await ready()
    await user.click(circle('a'))

    expect(JSON.parse(dragged(tile('b')).getData(ASSETS_TYPE))).toEqual(['b'])
  })

  it('never starts from a touch, which scrolls instead', async () => {
    gridApi()
    await ready()

    fireEvent.pointerDown(tile('a'), { pointerType: 'touch' })
    expect(fireEvent.dragStart(tile('a'), { dataTransfer: new DataTransfer() })).toBe(false)
  })

  it('adds more than a command takes in batches, going on past a refused one and saying how many failed', async () => {
    let sent = 0
    const calls = gridApi({
      'POST /api/commands': (call) => {
        sent += 1
        return sent === 2 ? apiError(404, 'assets_not_found') : applied(call)
      },
    })
    await ready()
    const ids = Array.from({ length: 2500 }, (_, index) => `asset-${index}`)
    const transfer = new DataTransfer()
    transfer.setData(ASSETS_TYPE, JSON.stringify(ids))

    fireEvent.drop(await sidebarAlbum(), { dataTransfer: transfer })

    expect(
      await screen.findByText(m.batch_failed({ count: 1000, failed: '1,000', total: '2,500', done: '1,500' })),
    ).toBeTruthy()
    const commands = commandsIn(calls)
    expect(commands.map((command) => command.type)).toEqual(['addToAlbum', 'addToAlbum', 'addToAlbum'])
    expect(commands.flatMap((command) => ('assetIds' in command ? command.assetIds : []))).toEqual(ids)
  })

  it('adds the others when some dragged assets are in the trash, and says so without restoring them', async () => {
    const calls = gridApi({
      'POST /api/commands': (call) => {
        const command = commandOf(call).command
        return 'assetIds' in command && command.assetIds.includes('a')
          ? json(409, { error: 'asset_trashed', message: 'in the trash', assetIds: ['a'] })
          : applied(call)
      },
    })
    const { user } = await ready()
    await user.click(circle('a'))
    await user.click(circle('b'))
    const transfer = dragged(tile('b'))

    fireEvent.drop(await sidebarAlbum(), { dataTransfer: transfer })

    expect(await screen.findByText(m.album_added({ album: lake.name }))).toBeTruthy()
    expect(await screen.findByText(m.album_trashed({ count: 1, shown: '1', album: lake.name }))).toBeTruthy()
    expect(screen.queryByText(m.error_asset_trashed())).toBeNull()
    expect(commandsIn(calls)).toEqual([
      { type: 'addToAlbum', albumId: lake.id, assetIds: ['a', 'b'] },
      { type: 'addToAlbum', albumId: lake.id, assetIds: ['b'] },
    ])
  })

  it('ignores a drop whose ids are malformed', async () => {
    const calls = gridApi()
    await ready()
    const transfer = new DataTransfer()
    transfer.setData(ASSETS_TYPE, '{"not":"a list"}')

    fireEvent.drop(await sidebarAlbum(), { dataTransfer: transfer })

    expect(commandsIn(calls)).toEqual([])
  })

  it('keeps clicks on tiles picking and opening after a drag', async () => {
    gridApi()
    const { router, user } = await ready()
    fireEvent.dragEnd(tile('a'), { dataTransfer: dragged(tile('a')) })

    await user.click(circle('a'))
    await user.keyboard('{Shift>}')
    await user.click(tile('c'))
    await user.keyboard('{/Shift}')
    expect(within(await bar()).getByText(m.selection_count({ shown: '3' }))).toBeTruthy()
    await user.keyboard('{Escape}')
    await user.click(tile('b'))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
  })
})
