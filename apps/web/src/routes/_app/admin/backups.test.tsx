import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { formatBytes, formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const admin = { ...me, isAdmin: true }
const saved = { snapshotsEnabled: true, trashDays: 30 }

type Handlers = Parameters<typeof mockApi>[0]

async function openBackups(patch?: (call: ApiCall) => Response | Promise<Response>, handlers: Handlers = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, admin),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/settings': () => json(200, saved),
    'GET /api/admin/snapshots': () => json(200, []),
    ...(patch && { 'PATCH /api/admin/settings': patch }),
    ...handlers,
  })
  const rendered = renderApp('/admin/backups')
  await screen.findByRole('switch', { name: m.settings_snapshots_label() })
  return { calls, ...rendered }
}

const snapshotsSwitch = () => screen.getByRole('switch', { name: m.settings_snapshots_label() })
const save = () => screen.getByRole('button', { name: m.settings_save() })

describe('snapshot setting', () => {
  it('shows the saved setting', async () => {
    await openBackups()

    expect(snapshotsSwitch().getAttribute('aria-checked')).toBe('true')
    expect(save().hasAttribute('disabled')).toBe(true)
  })

  it('saves the change and says so', async () => {
    const { calls, user } = await openBackups((call) => json(200, { ...saved, ...Object(call.body) }))

    await user.click(snapshotsSwitch())
    await user.click(save())

    expect(await screen.findByText(m.settings_saved())).toBeTruthy()
    expect(calls.find((call) => call.method === 'PATCH')?.body).toEqual({ snapshotsEnabled: false })
    await waitFor(() => expect(save().hasAttribute('disabled')).toBe(true))
  })

  it('offers to save only while it differs from the saved one', async () => {
    const { user } = await openBackups()

    await user.click(snapshotsSwitch())
    expect(save().hasAttribute('disabled')).toBe(false)
    await user.click(snapshotsSwitch())
    expect(save().hasAttribute('disabled')).toBe(true)
  })

  it('keeps the change and says why when saving fails', async () => {
    const { user } = await openBackups(() => Promise.reject(new TypeError('Failed to fetch')))

    await user.click(snapshotsSwitch())
    await user.click(save())

    expect(await screen.findByText(m.error_network())).toBeTruthy()
    expect(snapshotsSwitch().getAttribute('aria-checked')).toBe('false')
    expect(save().hasAttribute('disabled')).toBe(false)
  })

  it('shows a refusal of the server as a message', async () => {
    const { user } = await openBackups(() => apiError(500, 'internal'))

    await user.click(snapshotsSwitch())
    await user.click(save())

    expect(await screen.findByText(m.error_internal())).toBeTruthy()
  })

  it('offers to try again when the settings cannot be loaded, and lists the snapshots meanwhile', async () => {
    let fail = true
    mockApi({
      'GET /api/me': () => json(200, admin),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      'GET /api/admin/settings': () => (fail ? new Response('<html></html>', { status: 200 }) : json(200, saved)),
      'GET /api/admin/snapshots': () => json(200, []),
    })
    const { user } = renderApp('/admin/backups')

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
    expect(await screen.findByText(m.snapshots_empty())).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    expect(await screen.findByRole('switch', { name: m.settings_snapshots_label() })).toBeTruthy()
  })
})

const snapshot = (name: string, createdAt: string, size: number) => ({ name, createdAt, size })
const older = snapshot('elea-20261220T020000Z.sqlite', '2026-12-20T02:00:00Z', 48_200_000)
const newer = snapshot('elea-20261221T020000Z.sqlite', '2026-12-21T02:00:00Z', 48_500_000)
const made = snapshot('elea-20261222T091500Z.sqlite', '2026-12-22T09:15:00Z', 48_600_000)

const snapshotList = () => screen.getByRole('list', { name: m.snapshots_title() })
const makeSnapshot = () => screen.getByRole('button', { name: m.snapshots_create() })

describe('snapshots', () => {
  it('lists the snapshots with their time and size and says where they are', async () => {
    await openBackups(undefined, { 'GET /api/admin/snapshots': () => json(200, [newer, older]) })

    await screen.findByRole('list', { name: m.snapshots_title() })
    const items = within(snapshotList()).getAllByRole('listitem')
    expect(items.map((item) => item.textContent)).toEqual([
      `${formatDateTime(newer.createdAt)}${formatBytes(newer.size)}`,
      `${formatDateTime(older.createdAt)}${formatBytes(older.size)}`,
    ])
    expect(screen.getByText(m.snapshots_where())).toBeTruthy()
  })

  it('says when there is none yet', async () => {
    await openBackups()

    expect(await screen.findByText(m.snapshots_empty())).toBeTruthy()
  })

  it('makes one on request, shows that it is busy, and lists it', async () => {
    let finish: (response: Response) => void = () => {}
    let list = [newer]
    const { calls, user } = await openBackups(undefined, {
      'GET /api/admin/snapshots': () => json(200, list),
      'POST /api/admin/snapshots': () =>
        new Promise<Response>((resolve) => {
          finish = resolve
        }),
    })
    await screen.findByRole('list', { name: m.snapshots_title() })

    await user.click(makeSnapshot())

    const busy = await screen.findByRole('button', { name: `${m.ui_loading()} ${m.snapshots_creating()}` })
    expect(busy.hasAttribute('disabled')).toBe(true)
    list = [made, newer]
    finish(json(201, made))
    expect(await screen.findByText(m.snapshots_created())).toBeTruthy()
    await waitFor(() => expect(within(snapshotList()).getAllByRole('listitem')).toHaveLength(2))
    expect(makeSnapshot().hasAttribute('disabled')).toBe(false)
    expect(calls.filter((call) => call.method === 'PATCH')).toEqual([])
  })

  it('says why making one failed and lets the admin try again', async () => {
    const { user } = await openBackups(undefined, {
      'POST /api/admin/snapshots': () => apiError(500, 'internal'),
    })
    await screen.findByText(m.snapshots_empty())

    await user.click(makeSnapshot())

    expect(await screen.findByText(m.error_internal())).toBeTruthy()
    expect(makeSnapshot().hasAttribute('disabled')).toBe(false)
  })
})
