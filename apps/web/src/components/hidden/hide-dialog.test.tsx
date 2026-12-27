import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import { userEvent } from '@testing-library/user-event'
import { Toaster } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { PhotoToHide } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, applied, commandOf, commandsIn, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { withWindowLayout } from '@/test/layout'
import { bucket, detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'
import { withMotionTokens } from '@/test/tokens'

import { HideDialog } from './hide-dialog'

let restore: (() => void)[]

beforeEach(() => {
  restore = [withLayoutWidth(1000), withMotionTokens()]
  withWindowLayout()
})

afterEach(() => {
  for (const undo of restore) undo()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const stack = { id: 's', size: 2 }
const all = [
  entry('a', '2024-06', 20),
  entry('b', '2024-06', 10, { stack }),
  entry('c', '2024-06', 5, { libraryId: shared.id }),
]
const toHide = (assetIds: string[], photo: Partial<PhotoToHide> = {}): PhotoToHide => ({
  assetIds,
  inSharedLibrary: false,
  contributed: [],
  leavesAlbums: false,
  ...photo,
})
const counted = (count: number) => ({ count, shown: String(count) })

/** A library whose photos go as they are hidden; `b` stands for a stack with `b2`. */
function libraryApi(photos: PhotoToHide[] = [], overrides: Parameters<typeof mockApi>[0] = {}) {
  let left = all
  const known = (id: string) => () => {
    const found = [...left, ...(left.some((asset) => asset.id === 'b') ? [entry('b2', '2024-06', 10)] : [])].find(
      (asset) => asset.id === id,
    )
    return found
      ? json(200, detail(found, { stackId: id.startsWith('b') ? 's' : null }))
      : apiError(404, 'asset_not_found')
  }
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/timeline/buckets?scope=all': () => json(200, left.length > 0 ? [bucket('2024-06', left.length)] : []),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, left),
    'GET /api/timeline/stacks/s': () =>
      json(200, {
        id: 's',
        kind: 'burst',
        keyAssetId: 'b',
        assets: [entry('b', '2024-06', 10), entry('b2', '2024-06', 10)],
      }),
    ...Object.fromEntries(['a', 'b', 'b2', 'c'].map((id) => [`GET /api/assets/${id}`, known(id)])),
    'POST /api/hidden/preview': () => json(200, { photos }),
    'POST /api/commands': (call: ApiCall) => {
      const { command } = commandOf(call)
      if (command.type === 'hide') left = left.filter(({ id }) => !command.assetIds.includes(id))
      if (command.type === 'undoHide') left = all
      return applied(call)
    },
    ...overrides,
  })
  return { calls }
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)
type User = ReturnType<typeof renderApp>['user']

async function askInGrid(user: User, ...ids: string[]) {
  for (const id of ids) {
    const shown = await waitFor(() => tile(id) ?? Promise.reject(new Error(id)))
    await user.click(within(shown.parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  }
  const bar = await screen.findByRole('toolbar', { name: m.selection_label() })
  await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name: m.action_hide() }))
  return screen.findByRole('alertdialog', { name: m.hide_title(counted(ids.length)) })
}
const hideIn = async (user: User, dialog: HTMLElement) => {
  const button = within(dialog).getByRole('button', { name: m.action_hide() })
  await waitFor(() => expect(button.hasAttribute('disabled')).toBe(false))
  await user.click(button)
}

describe('hiding', () => {
  it('hides what is picked, and takes that back', async () => {
    const { calls } = libraryApi()
    const { user } = renderApp('/')

    const dialog = await askInGrid(user, 'a', 'c')
    expect(within(dialog).getByText(m.hide_description())).toBeTruthy()
    expect(within(dialog).queryByRole('list')).toBeNull()
    expect(within(dialog).queryByRole('button', { name: m.hide_move() })).toBeNull()
    await hideIn(user, dialog)

    expect(await screen.findByText(m.hide_done(counted(2)))).toBeTruthy()
    await waitFor(() => expect(tile('a')).toBeNull())
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()
    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    await waitFor(() => expect(tile('a')).toBeTruthy())
    const hide = calls.find((call) => call.path === '/api/commands')
    expect(commandsIn(calls)).toEqual([
      { type: 'hide', assetIds: ['a', 'c'] },
      { type: 'undoHide', commandId: commandOf(hide).id },
    ])
  })

  it('says first what goes along, who goes on seeing it and who does not', async () => {
    libraryApi([
      toHide(['b', 'copy'], { inSharedLibrary: true, leavesAlbums: true }),
      toHide(['b2'], { leavesAlbums: true }),
    ])
    const { user } = renderApp('/')

    const dialog = await askInGrid(user, 'b')

    const facts = within(await within(dialog).findByRole('list')).getAllByRole('listitem')
    expect(facts.map((fact) => fact.textContent)).toEqual([
      m.hide_along(counted(1)),
      m.hide_shared(counted(1)),
      m.hide_leaving(counted(2)),
    ])
    expect(within(dialog).queryByRole('button', { name: m.hide_move() }), 'others added them').toBeNull()
  })

  it('moves what the user added out of the shared library first when asked to', async () => {
    const { calls } = libraryApi([toHide(['c'], { inSharedLibrary: true, contributed: ['c'] })], {
      'POST /api/assets/move': () => empty(),
    })
    const { user } = renderApp('/')

    const dialog = await askInGrid(user, 'a', 'c')
    await user.click(await within(dialog).findByRole('button', { name: m.hide_move() }))

    expect(await screen.findByText(m.hide_done(counted(2)))).toBeTruthy()
    const changes = calls.filter(({ path }) => path === '/api/assets/move' || path === '/api/commands')
    expect(changes[0]?.body).toEqual({ assetIds: ['c'], target: 'personal' })
    expect(commandsIn(calls)).toEqual([{ type: 'hide', assetIds: ['a', 'c'] }])
  })

  it('hides nothing that could not be moved', async () => {
    const { calls } = libraryApi([toHide(['c'], { inSharedLibrary: true, contributed: ['c'] })], {
      'POST /api/assets/move': () => apiError(403, 'move_forbidden'),
    })
    const { user } = renderApp('/')

    const dialog = await askInGrid(user, 'c')
    await user.click(await within(dialog).findByRole('button', { name: m.hide_move() }))

    expect(await screen.findByText(m.error_move_forbidden())).toBeTruthy()
    expect(screen.getByRole('alertdialog')).toBe(dialog)
    expect(commandsIn(calls)).toEqual([])
  })

  it('does not hide without having said what it comes to', async () => {
    let answer = () => apiError(500, 'internal')
    const { calls } = libraryApi([], { 'POST /api/hidden/preview': () => answer() })
    const { user } = renderApp('/')

    const dialog = await askInGrid(user, 'a')
    const retry = await within(dialog).findByRole('button', { name: m.error_retry() })
    expect(within(dialog).getByRole('button', { name: m.action_hide() }).hasAttribute('disabled')).toBe(true)
    answer = () => json(200, { photos: [toHide(['a'], { inSharedLibrary: true })] })
    await user.click(retry)
    expect(await within(dialog).findByText(m.hide_shared(counted(1)))).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(commandsIn(calls)).toEqual([])
  }, 15_000)

  it('counts and moves a photo once that several batches tell of, and hides them all', async () => {
    const ids = Array.from({ length: 1200 }, (_, index) => `p${index}`)
    // One stack of the last photo of the first batch, the first one of the second and one that is not picked.
    const stacked = [
      toHide(['p999'], { inSharedLibrary: true, contributed: ['p999'], leavesAlbums: true }),
      toHide(['copy', 'p1000'], { inSharedLibrary: true, contributed: ['p1000'] }),
      toHide(['more']),
    ]
    const hidden = new Set<string>()
    const named = ({ body }: ApiCall) => (body as { assetIds: string[] }).assetIds
    const calls = mockApi({
      'POST /api/hidden/preview': () => json(200, { photos: stacked }),
      'POST /api/assets/move': () => empty(),
      'POST /api/commands': (call: ApiCall) => {
        const { command } = commandOf(call)
        if (command.type !== 'hide') return applied(call)
        const gone = command.assetIds.filter((id) => hidden.has(id))
        if (gone.length > 0) return apiError(404, 'assets_not_found', gone)
        for (const id of command.assetIds) hidden.add(id)
        if (command.assetIds.includes('p999')) hidden.add('p1000')
        return applied(call)
      },
    })
    const [onOpenChange, onHidden] = [vi.fn(), vi.fn()]
    const user = userEvent.setup()
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Toaster />
        <HideDialog open ids={ids} onOpenChange={onOpenChange} onHidden={onHidden} />
      </QueryClientProvider>,
    )

    const facts = within(await screen.findByRole('list')).getAllByRole('listitem')
    expect(facts.map((fact) => fact.textContent)).toEqual([
      m.hide_along(counted(1)),
      m.hide_shared(counted(2)),
      m.hide_leaving(counted(1)),
    ])
    await user.click(screen.getByRole('button', { name: m.hide_move() }))

    expect(await screen.findByText(m.hide_done({ count: 1200, shown: formatCount(1200) }))).toBeTruthy()
    expect(calls.filter(({ path }) => path === '/api/assets/move').map(named)).toEqual([['p999', 'p1000']])
    expect(hidden.size).toBe(1200)
    expect(screen.queryByText(m.batch_gone(counted(1)))).toBeNull()
    expect(onOpenChange).toHaveBeenCalledWith(false)
    expect(onHidden).toHaveBeenCalled()
  })

  it('does not say hidden of what is in the trash, where it still shows', async () => {
    mockApi({
      'POST /api/hidden/preview': () => json(200, { photos: [] }),
      'POST /api/commands': (call: ApiCall) => {
        const { command } = commandOf(call)
        const trashed = command.type === 'hide' && command.assetIds.includes('b')
        return trashed ? apiError(409, 'asset_trashed', ['b']) : applied(call)
      },
    })
    const user = userEvent.setup()
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Toaster />
        <HideDialog open ids={['a', 'b']} onOpenChange={vi.fn()} onHidden={vi.fn()} />
      </QueryClientProvider>,
    )

    const button = await screen.findByRole('button', { name: m.action_hide() })
    await waitFor(() => expect(button.hasAttribute('disabled')).toBe(false))
    await user.click(button)

    expect(await screen.findByText(m.hide_done(counted(1)))).toBeTruthy()
    expect(await screen.findByText(m.batch_gone(counted(1)))).toBeTruthy()
  })

  it('goes on in the viewer past the rest of the stack, and keeps nothing of the photo', async () => {
    const { calls } = libraryApi([toHide(['b2'])])
    const { router, user } = renderApp('/photos/b')
    const viewer = await screen.findByRole('dialog')
    await user.click(await within(viewer).findByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.action_hide() }))
    await hideIn(user, await screen.findByRole('alertdialog'))

    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    expect(await screen.findByText(m.hide_done(counted(1)))).toBeTruthy()
    const asked = () => calls.filter(({ path }) => path === '/api/assets/b').length
    const before = asked()
    await router.navigate({ to: '/photos/$assetId', params: { assetId: 'b' } })
    expect(await screen.findByText(m.error_asset_not_found())).toBeTruthy()
    expect(asked()).toBeGreaterThan(before)
  })
})
