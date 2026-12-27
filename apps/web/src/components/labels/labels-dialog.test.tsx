import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { AssetLabels } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const IDS = ['a', 'b', 'c']
const june = IDS.map((id, index) => entry(id, '2024-06', 20 - index))

/** A server that keeps the labels of three photos; `labels` may be changed as by somebody else. */
function labelsApi(labels: Map<string, AssetLabels>, overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 3)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, june),
    'GET /api/assets/a': () => json(200, detail(entry('a', '2024-06', 20))),
    'GET /api/keywords?scope=all': () => json(200, [{ name: 'Strand', assetCount: 9 }]),
    'POST /api/assets/labels': (call) => {
      const { assetIds } = call.body as { assetIds: string[] }
      const gone = assetIds.filter((id) => !labels.has(id))
      return gone.length > 0
        ? apiError(404, 'assets_not_found', gone)
        : json(
            200,
            assetIds.map((id) => labels.get(id)),
          )
    },
    'POST /api/commands': (call) => {
      const [command] = commandsIn([call])
      if (command?.type === 'setRating') {
        for (const id of command.assetIds) set(labels, id, { rating: command.rating ?? null })
      }
      if (command?.type === 'changeKeywords') {
        const { add = [], remove = [] } = command
        for (const id of command.assetIds) {
          const kept = (labels.get(id)?.keywords ?? []).filter((name) => !remove.includes(name))
          set(labels, id, { keywords: [...new Set([...kept, ...add])] })
        }
      }
      return applied(call)
    },
    ...overrides,
  })
}

function set(labels: Map<string, AssetLabels>, id: string, change: Partial<AssetLabels>) {
  const asset = labels.get(id)
  if (asset) labels.set(id, { ...asset, ...change })
}

const threePhotos = () =>
  new Map<string, AssetLabels>([
    ['a', { assetId: 'a', rating: 3, keywords: ['Boot', 'Zoo'] }],
    ['b', { assetId: 'b', rating: null, keywords: ['Zoo'] }],
    ['c', { assetId: 'c', rating: 3, keywords: ['Zoo'] }],
  ])

const circle = (id: string) =>
  within(document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)?.parentElement ?? document.body).getByRole(
    'button',
    { name: m.tile_select() },
  )

async function openDialog(ids = IDS) {
  const { user } = renderApp('/')
  await waitFor(() => expect(document.querySelector('[data-asset-id="c"]')).toBeTruthy())
  for (const id of ids) await user.click(circle(id))
  const bar = await screen.findByRole('toolbar', { name: m.selection_label() })
  await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name: m.action_labels() }))
  const dialog = await screen.findByRole('dialog')
  await within(dialog).findByRole('group', { name: m.rating() })
  return { user, dialog }
}

const box = (dialog: HTMLElement, name: string) => within(dialog).getByRole('checkbox', { name })
const toldOf = (element: HTMLElement) =>
  document.getElementById(element.getAttribute('aria-describedby') ?? '')?.textContent
const save = (dialog: HTMLElement) => within(dialog).getByRole<HTMLButtonElement>('button', { name: m.ui_save() })
const three = { shown: '3', total: '3' }

describe('the stars and keywords of a selection', () => {
  it('says in words what all have and what only some do', async () => {
    labelsApi(threePhotos())
    const { user, dialog } = await openDialog()

    expect(dialog.textContent).toContain(m.labels_description({ count: 3, shown: '3' }))
    expect(dialog.textContent).toContain(`${m.rating_stars({ count: 3 })} ${m.labels_some({ shown: '2', total: '3' })}`)
    expect(dialog.textContent).toContain(`${m.labels_unrated()} ${m.labels_some({ shown: '1', total: '3' })}`)
    const [zoo, boot] = [box(dialog, 'Zoo'), box(dialog, 'Boot')]
    expect([zoo.getAttribute('aria-checked'), toldOf(zoo)]).toEqual(['true', m.labels_every(three)])
    expect([boot.getAttribute('aria-checked'), toldOf(boot)]).toEqual([
      'mixed',
      m.labels_some({ shown: '1', total: '3' }),
    ])
    expect(save(dialog).disabled).toBe(true)

    // All, none, and as it was.
    await user.click(boot)
    expect([boot.getAttribute('aria-checked'), toldOf(boot)]).toEqual(['true', m.labels_added(three)])
    expect(save(dialog).disabled).toBe(false)
    await user.click(boot)
    expect([boot.getAttribute('aria-checked'), toldOf(boot)]).toEqual(['false', m.labels_removed()])
    await user.click(boot)
    expect(boot.getAttribute('aria-checked')).toBe('mixed')
    expect(save(dialog).disabled).toBe(true)
  })

  it('changes only what was touched, and gives each photo back what it had', async () => {
    const labels = threePhotos()
    const calls = labelsApi(labels)
    const { user, dialog } = await openDialog()

    await user.click(within(dialog).getByRole('button', { name: m.rating_stars({ count: 5 }) }))
    await user.click(box(dialog, 'Zoo'))
    await user.type(within(dialog).getByRole('combobox', { name: m.labels_add() }), 'Strand')
    await user.click(await screen.findByRole('option', { name: 'Strand' }))
    await user.click(save(dialog))

    expect(await screen.findByText(m.labels_done({ count: 3, shown: '3' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([
      { type: 'setRating', assetIds: IDS, rating: 5 },
      { type: 'changeKeywords', assetIds: IDS, add: [], remove: ['Zoo'] },
      { type: 'changeKeywords', assetIds: IDS, add: ['Strand'], remove: [] },
    ])
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    expect(await screen.findByText(m.labels_undone({ count: 3, shown: '3' }))).toBeTruthy()
    for (const [id, before] of threePhotos()) {
      expect({ ...labels.get(id), keywords: labels.get(id)?.keywords.toSorted() }).toEqual(before)
    }
  })

  it('says how many could not be given back, as somebody changed them since or they are gone', async () => {
    const labels = threePhotos()
    labelsApi(labels)
    const { user, dialog } = await openDialog()
    await user.click(within(dialog).getByRole('button', { name: m.rating_none() }))
    await user.click(box(dialog, 'Boot'))
    await user.click(save(dialog))
    const undo = await screen.findByRole('button', { name: m.action_undo() })
    set(labels, 'b', { rating: 1 })
    labels.delete('c')
    await user.click(undo)

    expect(await screen.findByText(m.labels_undone({ count: 1, shown: '1' }))).toBeTruthy()
    expect(screen.getByText(m.labels_kept({ count: 2, shown: '2' }))).toBeTruthy()
    expect(labels.get('a')).toMatchObject({ rating: 3, keywords: ['Boot', 'Zoo'] })
    expect(labels.get('b')).toMatchObject({ rating: 1, keywords: ['Zoo', 'Boot'] })
  })

  it('offers to take it back again when the server cannot say what they have now', async () => {
    const labels = threePhotos()
    let away = false
    labelsApi(labels, {
      'POST /api/assets/labels': (call: ApiCall) => {
        const { assetIds } = call.body as { assetIds: string[] }
        if (away) return apiError(503, 'internal')
        return json(
          200,
          assetIds.map((id) => labels.get(id)),
        )
      },
    })
    const { user, dialog } = await openDialog()
    await user.click(within(dialog).getByRole('button', { name: m.rating_stars({ count: 1 }) }))
    await user.click(save(dialog))
    const undo = await screen.findByRole('button', { name: m.action_undo() })
    away = true
    await user.click(undo)
    await waitFor(() => expect(undo.isConnected).toBe(false))
    expect(labels.get('a')?.rating).toBe(1)

    away = false
    await user.click(await screen.findByRole('button', { name: m.action_undo() }))
    await waitFor(() => expect(labels.get('a')?.rating).toBe(3))
    expect(labels.get('b')?.rating).toBeNull()
  })

  it('shows a single photo without counting, whose stars go when pressed again', async () => {
    const calls = labelsApi(threePhotos())
    const { user, dialog } = await openDialog(['a'])
    expect(toldOf(box(dialog, 'Zoo'))).toBe('')
    const stars = within(dialog).getByRole('button', { name: m.rating_stars({ count: 3 }) })
    expect(stars.getAttribute('aria-pressed')).toBe('true')
    await user.click(stars)
    await user.click(save(dialog))
    await screen.findByText(m.labels_done({ count: 1, shown: '1' }))
    expect(commandsIn(calls)).toEqual([{ type: 'setRating', assetIds: ['a'], rating: null }])
  })
})
