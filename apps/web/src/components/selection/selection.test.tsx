import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { formatMonth } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { albumOf } from '@/test/albums'
import { apiError, applied, commandOf, commandsIn, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { ben, bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const june = [
  entry('a', '2024-06', 20, { favourite: true }),
  entry('b', '2024-06', 10),
  entry('c', '2024-06', 5, { libraryId: shared.id }),
  entry('d', '2024-06', 2, { libraryId: shared.id, contributorId: ben.id }),
]

function gridApi(overrides: Record<string, Parameters<typeof mockApi>[0][string]> = {}) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 4)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, june),
    'GET /api/assets/b': () => json(200, detail(entry('b', '2024-06', 10))),
    'POST /api/commands': applied,
    ...overrides,
  })
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? document.body
const circle = (id: string) =>
  within(tile(id).parentElement ?? document.body).getByRole('button', {
    name: (name) => name === m.tile_select() || name === m.tile_deselect(),
  })
const bar = () => screen.findByRole('toolbar', { name: m.selection_label() })
const count = (shown: number) => m.selection_count({ shown: String(shown) })

/** Does what stands behind the last button of the bar. */
async function chooseMore(user: ReturnType<typeof renderApp>['user'], name: string) {
  await user.click(within(await bar()).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name }))
}

/** The targets of a move, which are behind the last button of the bar. */
async function openMove(user: ReturnType<typeof renderApp>['user']) {
  await user.click(within(await bar()).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name: m.action_move() }))
}

async function ready() {
  await waitFor(() => expect(document.querySelector('[data-asset-id="d"]')).toBeTruthy())
}

describe('selection', () => {
  it('picks with the circle, then with clicks and Shift-clicks, and clears with Escape', async () => {
    gridApi()
    const { router, user } = renderApp('/')
    await ready()

    await user.click(circle('a'))
    expect(within(await bar()).getByText(count(1))).toBeTruthy()
    await user.click(tile('c'))
    expect(router.state.location.pathname).toBe('/')
    expect(within(await bar()).getByText(count(2))).toBeTruthy()
    await user.keyboard('{Shift>}')
    await user.click(tile('a'))
    await user.keyboard('{/Shift}')
    expect(within(await bar()).getByText(count(3))).toBeTruthy()
    await user.click(circle('a'))
    await user.keyboard('{Shift>}')
    await user.click(tile('d'))
    await user.keyboard('{/Shift}')
    expect(within(await bar()).getByText(count(4))).toBeTruthy()
    expect(tile('b').getAttribute('aria-label')).toContain(m.tile_selected())

    await user.keyboard('{Escape}')
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()
    await user.click(tile('b'))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
  })

  it('picks with Space and extends with Shift+Space from the keyboard', async () => {
    gridApi()
    const { user } = renderApp('/')
    await ready()

    tile('a').focus()
    await user.keyboard(' ')
    await user.keyboard('{ArrowRight}{ArrowRight}{Shift>} {/Shift}')

    expect(within(await bar()).getByText(count(3))).toBeTruthy()
  })

  it('extends a range with Shift and the arrow keys, and shrinks it again', async () => {
    gridApi()
    const { user } = renderApp('/')
    await ready()

    tile('a').focus()
    await user.keyboard('{Shift>}{ArrowRight}{ArrowRight}{/Shift}')
    expect(within(await bar()).getByText(count(3))).toBeTruthy()
    expect(document.activeElement).toBe(tile('c'))

    await user.keyboard('{Shift>}{ArrowLeft}{/Shift}')
    expect(within(await bar()).getByText(count(2))).toBeTruthy()
    expect(tile('c').getAttribute('aria-label')).not.toContain(m.tile_selected())
  })

  it('favourites more than a command takes in batches', async () => {
    const many = Array.from({ length: 1001 }, (_, index) => entry(`m${index}`, '2024-06', 20))
    const calls = gridApi({
      'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', many.length)]),
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, many),
    })
    const { user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="m0"]')).toBeTruthy())

    await user.click(screen.getByRole('button', { name: m.timeline_select_month({ month: formatMonth('2024-06') }) }))
    await user.click(within(await bar()).getByRole('button', { name: m.action_favourite() }))

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    expect(commandsIn(calls)).toEqual([
      { type: 'setFavourite', assetIds: many.slice(0, 1000).map((asset) => asset.id), favourite: true },
      { type: 'setFavourite', assetIds: ['m1000'], favourite: true },
    ])
  })

  it('picks a whole month and puts it back', async () => {
    gridApi()
    const { user } = renderApp('/')
    await ready()
    const month = formatMonth('2024-06')

    await user.click(screen.getByRole('button', { name: m.timeline_select_month({ month }) }))
    expect(within(await bar()).getByText(count(4))).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.timeline_deselect_month({ month }) }))

    await waitFor(() => expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull())
  })

  it('favourites what is picked at once, and with F', async () => {
    const favourites = new Set(['a'])
    const calls = gridApi({
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () =>
        json(
          200,
          june.map((asset) => ({ ...asset, favourite: favourites.has(asset.id) })),
        ),
      'POST /api/commands': (call) => {
        const { command } = commandOf(call)
        if (command.type === 'setFavourite') {
          for (const id of command.assetIds) {
            if (command.favourite) favourites.add(id)
            else favourites.delete(id)
          }
        }
        return applied(call)
      },
    })
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('b'))
    await user.click(tile('c'))

    await user.click(within(await bar()).getByRole('button', { name: m.action_favourite() }))

    expect(commandsIn(calls)).toEqual([{ type: 'setFavourite', assetIds: ['b', 'c'], favourite: true }])
    expect(tile('b').getAttribute('aria-label')).toContain(m.tile_favourite())
    await user.click(tile('a'))
    await user.keyboard('f')
    await waitFor(() =>
      expect(commandsIn(calls).at(-1)).toEqual({ type: 'setFavourite', assetIds: ['b', 'c', 'a'], favourite: false }),
    )
  })

  it('archives what is picked and lets go of it', async () => {
    let archived = false
    const calls = gridApi({
      'GET /api/assets/a': () => json(200, detail(entry('a', '2024-06', 20))),
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, archived ? june.slice(1) : june),
      'POST /api/commands': (call) => {
        archived = true
        return applied(call)
      },
    })
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('a'))

    expect(
      within(await bar())
        .getAllByRole('button')
        .map((button) => button.getAttribute('aria-label')),
    ).toEqual([
      m.selection_clear(),
      m.selection_all(),
      m.action_unfavourite(),
      m.action_add_to_album(),
      m.action_trash(),
      m.menu_more(),
    ])
    await chooseMore(user, m.action_archive())

    await waitFor(() => expect(document.querySelector('[data-asset-id="a"]')).toBeNull())
    expect(commandsIn(calls)).toEqual([{ type: 'setArchived', assetIds: ['a'], archived: true }])
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()
  })

  it('moves only where it may, says why not, and reports a refused move', async () => {
    const calls = gridApi({ 'POST /api/assets/move': () => apiError(403, 'move_forbidden') })
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('c'))
    await user.click(tile('d'))

    await openMove(user)
    const back = await screen.findByRole('menuitem', { name: new RegExp(m.move_to_personal()) })
    expect(back.getAttribute('aria-disabled')).toBe('true')
    expect(within(back).getByText(m.move_not_contributor())).toBeTruthy()
    const there = screen.getByRole('menuitem', { name: new RegExp(m.move_to_shared()) })
    expect(within(there).getByText(m.move_already_there())).toBeTruthy()

    await user.keyboard('{Escape}{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.click(tile('d'))
    await user.click(tile('b'))
    await openMove(user)
    fireEvent.click(await screen.findByRole('menuitem', { name: m.move_to_shared() }))

    expect(await screen.findByText(m.error_move_forbidden())).toBeTruthy()
    expect(calls.find((call) => call.path === '/api/assets/move')?.body).toEqual({
      assetIds: ['c', 'b'],
      target: 'shared',
    })
  })

  it('moves the others when one is gone, and says so', async () => {
    const calls = gridApi({
      'POST /api/assets/move': ({ body }) =>
        JSON.stringify(body).includes('"c"') ? apiError(404, 'assets_not_found', ['c']) : empty(),
    })
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('c'))
    await user.click(tile('b'))
    await openMove(user)
    fireEvent.click(await screen.findByRole('menuitem', { name: m.move_to_shared() }))

    expect(await screen.findByText(m.move_done_shared({ count: 1, shown: '1' }))).toBeTruthy()
    expect(screen.getByText(m.batch_gone({ count: 1, shown: '1' }))).toBeTruthy()
    const moves = calls.filter((call) => call.path === '/api/assets/move')
    expect(moves.map(({ body }) => body)).toEqual([
      { assetIds: ['c', 'b'], target: 'shared' },
      { assetIds: ['b'], target: 'shared' },
    ])
  })

  it('moves personal assets into the shared library', async () => {
    const calls = gridApi({ 'POST /api/assets/move': () => empty() })
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('b'))

    await openMove(user)
    fireEvent.click(await screen.findByRole('menuitem', { name: m.move_to_shared() }))

    expect(await screen.findByText(m.move_done_shared({ count: 1, shown: '1' }))).toBeTruthy()
    expect(calls.find((call) => call.path === '/api/assets/move')?.body).toEqual({ assetIds: ['b'], target: 'shared' })
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()
  })

  it('downloads what is picked as one ZIP archive, and says why the server refused one', async () => {
    let refuse = false
    // While the part of a trimmed video is made.
    const waits = [new Response(null, { status: 202 })]
    const calls = gridApi({
      'POST /api/downloads': () =>
        refuse ? apiError(400, 'download_too_large') : (waits.shift() ?? json(201, { id: 'zip-1' })),
    })
    const saved: string[] = []
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      if (this.hasAttribute('download')) saved.push(this.getAttribute('href') ?? '')
    })
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('a'))
    await user.click(tile('c'))

    await chooseMore(user, m.action_download())

    await waitFor(() => expect(saved).toEqual(['/api/downloads/zip-1']))
    expect(calls.find((call) => call.path === '/api/downloads')?.body).toEqual({ assetIds: ['a', 'c'] })
    expect(within(await bar()).getByText(count(2))).toBeTruthy()

    refuse = true
    await chooseMore(user, m.action_download())
    expect(await screen.findByText(m.error_download_too_large())).toBeTruthy()
    expect(saved).toHaveLength(1)
  })

  it('asks before moving to the trash, also with Delete', async () => {
    const calls = gridApi()
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('c'))

    await user.keyboard('{Delete}')
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText(m.trash_confirm_shared())).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.ui_cancel() }))
    expect(commandsIn(calls)).toEqual([])

    await user.click(within(await bar()).getByRole('button', { name: m.action_trash() }))
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() }))

    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['c'] }]))
  })

  it('trashes with Enter, and tries again with it after the server refused', async () => {
    let refuse = true
    const calls = gridApi({ 'POST /api/commands': (call) => (refuse ? apiError(403, 'forbidden') : applied(call)) })
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('b'))

    await user.keyboard('{Delete}')
    const confirm = within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.action_trash() })
    await waitFor(() => expect(document.activeElement).toBe(confirm))
    await user.keyboard('{Enter}')
    await waitFor(() => expect(document.querySelector('[data-sonner-toast]')).toBeTruthy())
    await waitFor(() => expect(confirm.getAttribute('aria-disabled')).not.toBe('true'))
    expect(document.activeElement).toBe(confirm)

    refuse = false
    await user.keyboard('{Enter}')
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(commandsIn(calls)).toEqual(Array.from({ length: 2 }, () => ({ type: 'trash', assetIds: ['b'] })))
  })

  describe('going on with the keyboard once what was picked is gone', () => {
    /** A library whose photos go once they are trashed or archived. */
    function shrinkingApi(overrides: Parameters<typeof gridApi>[0] = {}) {
      const gone = new Set<string>()
      const july = [entry('z', '2024-07', 3)]
      const left = (assets: typeof june) => assets.filter((asset) => !gone.has(asset.id))
      return gridApi({
        'GET /api/timeline/buckets?scope=all': () =>
          json(200, [bucket('2024-07', 1), ...(left(june).length > 0 ? [bucket('2024-06', left(june).length)] : [])]),
        'GET /api/timeline?scope=all&month=2024-07&offset=0&limit=2000': () => json(200, july),
        'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, left(june)),
        'POST /api/commands': (call) => {
          const { command } = commandOf(call)
          if (command.type === 'trash' || command.type === 'setArchived') {
            for (const id of command.assetIds) gone.add(id)
          }
          return applied(call)
        },
        ...overrides,
      })
    }
    const isGone = (id: string) => waitFor(() => expect(document.querySelector(`[data-asset-id="${id}"]`)).toBeNull())
    const hasFocus = (id: string) => waitFor(() => expect(document.activeElement).toBe(tile(id)))

    it('trashes with Delete and Enter and picks on from the next tile', async () => {
      const calls = shrinkingApi()
      const { user } = renderApp('/')
      await ready()

      act(() => tile('a').focus())
      await user.keyboard(' {Shift>}{ArrowRight}{/Shift}{Delete}')
      await screen.findByRole('alertdialog')
      await user.keyboard('{Enter}')
      await isGone('b')
      expect(commandsIn(calls)).toEqual([{ type: 'trash', assetIds: ['a', 'b'] }])

      await hasFocus('c')
      await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
      expect(document.activeElement).toBe(tile('c'))
      await user.keyboard('{Shift>}{ArrowRight}{/Shift}')
      expect(within(await bar()).getByText(count(2))).toBeTruthy()
      expect(document.activeElement).toBe(tile('d'))
    })

    it('gives the focus back only once', async () => {
      shrinkingApi()
      const { user } = renderApp('/')
      await ready()
      act(() => tile('a').focus())
      await user.keyboard(' {Delete}')
      await screen.findByRole('alertdialog')
      await user.keyboard('{Enter}')
      await isGone('a')
      await hasFocus('b')
      await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())

      // As when the tile is scrolled out of view.
      act(() => tile('b').blur())
      const change = document.body.appendChild(document.createElement('div'))
      await act(() => new Promise((resolve) => setTimeout(resolve, 50)))
      change.remove()
      expect(document.activeElement).toBe(document.body)
    })

    it('goes to the tile before when none is left after it', async () => {
      shrinkingApi()
      const { user } = renderApp('/')
      await ready()

      act(() => tile('d').focus())
      await user.keyboard(' {Delete}')
      await screen.findByRole('alertdialog')
      await user.keyboard('{Enter}')
      await isGone('d')
      await hasFocus('c')
    })

    it('does so after the buttons of the bar, for a month picked as a whole too', async () => {
      shrinkingApi()
      const { user } = renderApp('/')
      await ready()

      await user.click(circle('b'))
      await chooseMore(user, m.action_archive())
      await isGone('b')
      await hasFocus('c')

      await user.click(screen.getByRole('button', { name: m.timeline_select_month({ month: formatMonth('2024-06') }) }))
      await user.click(within(await bar()).getByRole('button', { name: m.action_trash() }))
      await screen.findByRole('alertdialog')
      await user.keyboard('{Enter}')
      await isGone('a')
      await hasFocus('z')
    })

    it('returns to the tile when nothing is trashed', async () => {
      const calls = shrinkingApi()
      const { user } = renderApp('/')
      await ready()

      act(() => tile('b').focus())
      await user.keyboard(' {Delete}')
      await screen.findByRole('alertdialog')
      await user.keyboard('{Escape}')
      await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
      await hasFocus('b')
      expect(within(await bar()).getByText(count(1))).toBeTruthy()
      expect(commandsIn(calls)).toEqual([])
    })

    it('leaves the focus where the user has moved on to', async () => {
      shrinkingApi()
      const { user } = renderApp('/')
      await ready()
      await user.click(circle('b'))
      const month = screen.getByRole('button', { name: m.timeline_select_month({ month: formatMonth('2024-07') }) })
      act(() => month.focus())
      await user.keyboard('{Delete}')
      await screen.findByRole('alertdialog')
      await user.keyboard('{Enter}')
      await isGone('b')
      await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
      expect(document.activeElement).toBe(month)
    })
  })

  it('archives, moves and trashes a stack with all its assets, and favourites only the one shown', async () => {
    const burst = { id: 'stack-1', size: 3 }
    const stacked = [entry('a', '2024-06', 20, { stack: burst }), ...june.slice(1)]
    const calls = gridApi({
      'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, stacked),
      'GET /api/timeline/stacks/stack-1?scope=all': () =>
        json(200, {
          id: 'stack-1',
          keyAssetId: 'a',
          assets: [
            entry('a0', '2024-06', 20, { stack: burst }),
            stacked[0],
            entry('a2', '2024-06', 20, { stack: burst }),
          ],
        }),
      'POST /api/assets/move': () => empty(),
    })
    const { user } = renderApp('/')
    await ready()
    expect(tile('a').getAttribute('aria-label')).toContain(m.tile_stack({ count: 3, shown: '3' }))
    await user.click(circle('a'))
    await user.click(tile('b'))

    await user.click(within(await bar()).getByRole('button', { name: m.action_favourite() }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    await user.click(within(await bar()).getByRole('button', { name: m.action_trash() }))
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText(m.trash_confirm_title({ count: 4, shown: '4' }))).toBeTruthy()
    expect(within(dialog).getByText(m.trash_confirm_stacks(), { exact: false })).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.action_trash() }))

    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'setFavourite', assetIds: ['a', 'b'], favourite: true },
        { type: 'trash', assetIds: ['a0', 'a', 'a2', 'b'] },
      ]),
    )
  })

  it('adds to an album, or to a new one under an id it made, whatever keys its name takes', async () => {
    const calls = gridApi({
      'GET /api/albums': () =>
        json(
          200,
          ['One', 'Two', 'Three', 'Four', 'Five', 'Summer'].map((name) =>
            albumOf({ id: name.toLowerCase(), name, assetCount: 3 }),
          ),
        ),
    })
    const { user } = renderApp('/')
    await ready()
    await user.click(circle('a'))

    await user.click(within(await bar()).getByRole('button', { name: m.action_add_to_album() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_other() }))
    let dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('button', { name: m.album_add() }))
    expect(within(dialog).getByText(m.album_choose_missing())).toBeTruthy()
    await user.click(within(dialog).getByRole('combobox'))
    await user.click(await screen.findByRole('option', { name: 'Summer' }))
    await user.click(within(dialog).getByRole('button', { name: m.album_add() }))

    expect(await screen.findByText(m.album_added({ album: 'Summer' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'addToAlbum', albumId: 'summer', assetIds: ['a'] }])

    await user.click(circle('b'))
    await user.click(within(await bar()).getByRole('button', { name: m.action_add_to_album() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_album_new() }))
    dialog = await screen.findByRole('dialog')
    await user.click(within(dialog).getByRole('button', { name: m.album_create_and_add() }))
    expect(within(dialog).getByText(m.name_missing())).toBeTruthy()
    await user.type(within(dialog).getByLabelText(m.album_new_name()), '  Lake-side +2  ')
    await user.click(within(dialog).getByRole('button', { name: m.album_create_and_add() }))

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(3))
    const [create, add] = commandsIn(calls).slice(1)
    expect(create).toMatchObject({ type: 'createAlbum', name: 'Lake-side +2' })
    expect(add).toEqual({
      type: 'addToAlbum',
      albumId: create?.type === 'createAlbum' ? create.albumId : '',
      assetIds: ['b'],
    })
    const [createId, addId] = calls
      .filter((call) => call.path === '/api/commands')
      .slice(1)
      .map((call) => commandOf(call).id)
    expect(createId).not.toBe(addId)
  })
})
