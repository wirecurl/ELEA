import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import type { UserEvent } from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { AssetTraits, CollectionProgress, TimelineAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => (restoreWidth = withLayoutWidth(1000)))

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const complete = { state: 'complete', photos: { read: 2, total: 2 } } as const
const progress: CollectionProgress = { contents: complete, qrCodes: complete }
const june = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]
const [first = entry('a', '2024-06', 20), second = entry('b', '2024-06', 10)] = june

const traits: AssetTraits = { receipt: true }

function api(overrides: Parameters<typeof mockApi>[0] = {}, photos: TimelineAsset[] = june) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/collections/progress?scope=all': () => json(200, progress),
    'GET /api/timeline/buckets': () => json(200, [bucket('2024-06', photos.length)]),
    'GET /api/timeline': () => json(200, photos),
    'GET /api/assets/a': () => json(200, detail(first, { traits })),
    'GET /api/assets/b': () => json(200, detail(second, { traits })),
    'POST /api/commands': applied,
    ...overrides,
  })
}

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)

async function pick(user: UserEvent, ...ids: string[]) {
  await waitFor(() => expect(tile('a')).toBeTruthy())
  for (const id of ids) {
    await user.click(within(tile(id)?.parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  }
  return within(await screen.findByRole('toolbar', { name: m.selection_label() }))
}

/** Opens what the photo in the viewer was recognised as. */
async function ask(user: UserEvent) {
  await screen.findByRole('dialog')
  await user.click(await screen.findByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name: m.menu_correct() }))
  // The way of the mouse into a submenu needs a layout, which happy-dom has none of.
  fireEvent.click(await screen.findByRole('menuitem', { name: m.menu_correct_content() }))
  return within(await screen.findByRole('dialog', { name: m.content_title() }))
}

describe('photos that do not belong in a collection', () => {
  it('are taken out of it, and put back', async () => {
    const calls = api()
    const { user } = renderApp('/collections/receipts')
    const bar = await pick(user, 'a', 'b')
    await user.click(bar.getByRole('button', { name: m.content_not_receipt() }))

    await screen.findByText(m.content_removed({ count: 2, shown: '2', collection: m.collection_receipts() }))
    await waitFor(() => expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull())
    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    await screen.findByText(m.correction_undone())
    expect(commandsIn(calls)).toEqual([
      { type: 'setContent', assetIds: ['a', 'b'], content: 'receipt', belongs: false },
      { type: 'setContent', assetIds: ['a', 'b'], content: 'receipt', belongs: true },
    ])
  })

  it('are all of those a stack stands for', async () => {
    const stacked = { ...first, stack: { id: 's', size: 2 } }
    const calls = api({ 'GET /api/timeline/stacks/s': () => json(200, { id: 's', assets: [first, second] }) }, [
      stacked,
    ])
    const { user } = renderApp('/collections/documents')
    const bar = await pick(user, 'a')
    await user.click(bar.getByRole('button', { name: m.content_not_document() }))

    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'setContent', assetIds: ['a', 'b'], content: 'document', belongs: false },
      ]),
    )
  })

  it('stay picked when the server refuses', async () => {
    api({ 'POST /api/commands': () => json(400, { error: 'invalid_request', message: '' }) })
    const { user } = renderApp('/collections/receipts')
    const bar = await pick(user, 'a')
    await user.click(bar.getByRole('button', { name: m.content_not_receipt() }))

    expect(await screen.findByText(m.error_invalid_request())).toBeTruthy()
    expect(screen.getByRole('toolbar', { name: m.selection_label() })).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.action_undo() })).toBeNull()
  })

  it.each(['/collections/qrCodes', '/collections/selfies', '/'])('cannot be told in %s', async (path) => {
    api()
    const { user } = renderApp(path)
    const bar = await pick(user, 'a')
    for (const name of [m.content_not_receipt(), m.content_not_document()])
      expect(bar.queryByRole('button', { name })).toBeNull()
  })
})

describe('what a photo was recognised as', () => {
  it('is corrected with what is wrong and what is missing, and undone', async () => {
    const calls = api()
    const { user, router } = renderApp('/photos/a')
    const dialog = await ask(user)
    const box = (name: string) => dialog.getByRole('checkbox', { name })
    expect(box(m.content_receipt()).getAttribute('aria-checked')).toBe('true')
    expect(box(m.content_document()).getAttribute('aria-checked')).toBe('false')

    await user.click(box(m.content_receipt()))
    await user.click(box(m.content_document()))
    await user.click(box(m.content_handwriting()))
    await user.click(box(m.content_handwriting()))
    await user.click(dialog.getByRole('button', { name: m.ui_save() }))

    await screen.findByText(m.content_changed())
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.content_title() })).toBeNull())
    expect(router.state.location.pathname).toBe('/photos/a')
    const changes = [
      { type: 'setContent', assetIds: ['a'], content: 'document', belongs: true },
      { type: 'setContent', assetIds: ['a'], content: 'receipt', belongs: false },
    ]
    expect(commandsIn(calls)).toEqual(changes)
    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    await screen.findByText(m.correction_undone())
    expect(commandsIn(calls).slice(2)).toEqual(changes.map((change) => ({ ...change, belongs: !change.belongs })))
  })

  it('is nothing at all when a receipt is said to be none, though it was found to be a document too', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const dialog = await ask(user)
    await user.click(dialog.getByRole('checkbox', { name: m.content_receipt() }))
    await user.click(dialog.getByRole('button', { name: m.ui_save() }))

    await screen.findByText(m.content_changed())
    expect(commandsIn(calls)).toEqual([
      { type: 'setContent', assetIds: ['a'], content: 'document', belongs: false },
      { type: 'setContent', assetIds: ['a'], content: 'receipt', belongs: false },
    ])
    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    await screen.findByText(m.correction_undone())
    expect(commandsIn(calls).slice(2)).toEqual([
      { type: 'setContent', assetIds: ['a'], content: 'receipt', belongs: true },
    ])
  })

  it('moves the viewer on when the photo leaves the collection it shows', async () => {
    api()
    const { user, router } = renderApp('/collections/receipts/a')
    const dialog = await ask(user)
    await user.click(dialog.getByRole('checkbox', { name: m.content_receipt() }))
    await user.click(dialog.getByRole('button', { name: m.ui_save() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/collections/receipts/b'))
  })

  it('stays open when the server refuses, and sends nothing without a change', async () => {
    const calls = api({ 'POST /api/commands': () => json(400, { error: 'invalid_request', message: '' }) })
    const { user } = renderApp('/photos/a')
    const dialog = await ask(user)
    await user.click(dialog.getByRole('checkbox', { name: m.content_document() }))
    await user.click(dialog.getByRole('button', { name: m.ui_save() }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(dialog.getByRole('checkbox', { name: m.content_document() }).getAttribute('aria-checked')).toBe('true')

    await user.click(dialog.getByRole('checkbox', { name: m.content_document() }))
    await user.click(dialog.getByRole('button', { name: m.ui_save() }))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.content_title() })).toBeNull())
    expect(commandsIn(calls)).toHaveLength(1)
  })
})
