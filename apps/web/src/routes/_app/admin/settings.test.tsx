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
const intact = { originals: 1200, checked: 400, lastCheckedAt: '2026-12-21T02:10:00Z', problems: [] }

type Handlers = Parameters<typeof mockApi>[0]

async function openSettings(patch?: (call: ApiCall) => Response | Promise<Response>, handlers: Handlers = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, admin),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/settings': () => json(200, saved),
    'GET /api/admin/snapshots': () => json(200, []),
    'GET /api/admin/integrity': () => json(200, intact),
    'GET /api/admin/oidc-providers': () => json(200, { redirectUri: null, providers: [] }),
    ...(patch && { 'PATCH /api/admin/settings': patch }),
    ...handlers,
  })
  const rendered = renderApp('/admin/settings')
  await screen.findByRole('switch', { name: m.settings_snapshots_label() })
  return { calls, ...rendered }
}

const trashDays = () => screen.getByLabelText<HTMLInputElement>(m.settings_trash_days_label())
const save = () => screen.getByRole('button', { name: m.settings_save() })

describe('settings', () => {
  it('shows the saved settings', async () => {
    await openSettings()

    expect(screen.getByRole('switch', { name: m.settings_snapshots_label() }).getAttribute('aria-checked')).toBe('true')
    expect(trashDays().value).toBe('30')
    expect(save().hasAttribute('disabled')).toBe(true)
  })

  it('saves only what changed and says so', async () => {
    const { calls, user } = await openSettings((call) => json(200, { ...saved, ...Object(call.body) }))

    await user.click(screen.getByRole('switch', { name: m.settings_snapshots_label() }))
    await user.click(save())

    expect(await screen.findByText(m.settings_saved())).toBeTruthy()
    expect(calls.find((call) => call.method === 'PATCH')?.body).toEqual({ snapshotsEnabled: false })
    await waitFor(() => expect(save().hasAttribute('disabled')).toBe(true))
  })

  it('saves the days in the trash', async () => {
    const { calls, user } = await openSettings((call) => json(200, { ...saved, ...Object(call.body) }))

    await user.clear(trashDays())
    await user.type(trashDays(), '90')
    await user.click(save())

    expect(await screen.findByText(m.settings_saved())).toBeTruthy()
    expect(calls.find((call) => call.method === 'PATCH')?.body).toEqual({ trashDays: 90 })
  })

  it.each(['0', '366', '2.5', ''])('refuses %j days before sending', async (value) => {
    const { calls, user } = await openSettings()

    await user.clear(trashDays())
    if (value) await user.type(trashDays(), value)
    await user.click(save())

    expect(screen.getByText(m.settings_trash_days_invalid())).toBeTruthy()
    expect(trashDays().getAttribute('aria-invalid')).toBe('true')
    expect(calls.filter((call) => call.method === 'PATCH')).toEqual([])
  })

  it('marks days the server refuses at their field', async () => {
    const { user } = await openSettings(() => apiError(400, 'invalid_trash_days'))

    await user.clear(trashDays())
    await user.type(trashDays(), '60')
    await user.click(save())

    expect(await screen.findByText(m.error_invalid_trash_days())).toBeTruthy()
    expect(trashDays().getAttribute('aria-invalid')).toBe('true')
  })

  it('keeps the changes and says why when saving fails', async () => {
    const { user } = await openSettings(() => Promise.reject(new TypeError('Failed to fetch')))

    await user.click(screen.getByRole('switch', { name: m.settings_snapshots_label() }))
    await user.click(save())

    expect(await screen.findByText(m.error_network())).toBeTruthy()
    expect(screen.getByRole('switch', { name: m.settings_snapshots_label() }).getAttribute('aria-checked')).toBe(
      'false',
    )
    expect(save().hasAttribute('disabled')).toBe(false)
  })

  it('offers to try again when the settings cannot be loaded', async () => {
    let fail = true
    mockApi({
      'GET /api/me': () => json(200, admin),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      'GET /api/admin/settings': () => (fail ? new Response('<html></html>', { status: 200 }) : json(200, saved)),
      'GET /api/admin/snapshots': () => json(200, []),
      'GET /api/admin/integrity': () => json(200, intact),
      'GET /api/admin/oidc-providers': () => json(200, { redirectUri: null, providers: [] }),
    })
    const { user } = renderApp('/admin/settings')

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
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
    await openSettings(undefined, { 'GET /api/admin/snapshots': () => json(200, [newer, older]) })

    await screen.findByRole('list', { name: m.snapshots_title() })
    const items = within(snapshotList()).getAllByRole('listitem')
    expect(items.map((item) => item.textContent)).toEqual([
      `${formatDateTime(newer.createdAt)}${formatBytes(newer.size)}`,
      `${formatDateTime(older.createdAt)}${formatBytes(older.size)}`,
    ])
    expect(screen.getByText(m.snapshots_where())).toBeTruthy()
  })

  it('says when there is none yet', async () => {
    await openSettings()

    expect(await screen.findByText(m.snapshots_empty())).toBeTruthy()
  })

  it('makes one on request, shows that it is busy, and lists it', async () => {
    let finish: (response: Response) => void = () => {}
    let list = [newer]
    const { calls, user } = await openSettings(undefined, {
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
    const { user } = await openSettings(undefined, {
      'POST /api/admin/snapshots': () => apiError(500, 'internal'),
    })
    await screen.findByText(m.snapshots_empty())

    await user.click(makeSnapshot())

    expect(await screen.findByText(m.error_internal())).toBeTruthy()
    expect(makeSnapshot().hasAttribute('disabled')).toBe(false)
  })
})

const problem = (index: number, change: object = {}) => ({
  sha256: index.toString(16).padStart(64, '0'),
  size: 3_100_000,
  problem: 'missing',
  checkedAt: '2026-12-21T02:11:00Z',
  verifiedAt: null,
  ...change,
})

const integrity = () => screen.getByRole('region', { name: m.integrity_title() })

describe('integrity', () => {
  it('reports calmly when nothing is wrong, with the time of the last check', async () => {
    await openSettings()

    expect(await within(integrity()).findByText(m.integrity_ok())).toBeTruthy()
    expect(
      within(integrity()).getByText(m.integrity_last_checked({ date: formatDateTime(intact.lastCheckedAt) }), {
        exact: false,
      }),
    ).toBeTruthy()
    expect(
      within(integrity()).getByText(m.integrity_progress({ checked: '400', originals: '1,200' }), { exact: false }),
    ).toBeTruthy()
  })

  it('says when nothing was checked yet', async () => {
    await openSettings(undefined, {
      'GET /api/admin/integrity': () => json(200, { originals: 0, checked: 0, lastCheckedAt: null, problems: [] }),
    })

    expect(await within(integrity()).findByText(m.integrity_never_checked(), { exact: false })).toBeTruthy()
  })

  it('lists missing and damaged originals with their checksum and when they were found', async () => {
    const problems = [
      problem(1),
      problem(2, { problem: 'wrongHash', verifiedAt: '2026-11-21T02:00:00Z' }),
      problem(3, { problem: 'unreadable' }),
      problem(4, { problem: 'wrongSize' }),
    ]
    await openSettings(undefined, { 'GET /api/admin/integrity': () => json(200, { ...intact, problems }) })

    expect(await within(integrity()).findByText(m.integrity_problems({ count: 4, shown: '4' }))).toBeTruthy()
    expect(within(integrity()).queryByText(m.integrity_ok())).toBeNull()
    const items = within(
      screen.getByRole('list', { name: m.integrity_problems({ count: 4, shown: '4' }) }),
    ).getAllByRole('listitem')
    expect(items).toHaveLength(4)
    const [missing, damaged, unreadable, wrongSize] = items
    expect(within(missing).getByText(m.integrity_problem_missing())).toBeTruthy()
    expect(within(missing).getByText(problems[0].sha256)).toBeTruthy()
    expect(within(missing).getByText(m.integrity_never_intact(), { exact: false })).toBeTruthy()
    expect(
      within(missing).getByText(m.integrity_found({ date: formatDateTime(problems[0].checkedAt) }), { exact: false }),
    ).toBeTruthy()
    expect(within(damaged).getByText(m.integrity_problem_wrong_hash())).toBeTruthy()
    expect(
      within(damaged).getByText(m.integrity_intact_last({ date: formatDateTime('2026-11-21T02:00:00Z') }), {
        exact: false,
      }),
    ).toBeTruthy()
    expect(within(unreadable).getByText(m.integrity_problem_unreadable())).toBeTruthy()
    expect(within(wrongSize).getByText(m.integrity_problem_wrong_size())).toBeTruthy()
  })

  it('lists the first hundred of many problems and counts the rest', async () => {
    const problems = Array.from({ length: 103 }, (_, index) => problem(index))
    await openSettings(undefined, { 'GET /api/admin/integrity': () => json(200, { ...intact, problems }) })

    const list = await screen.findByRole('list', { name: m.integrity_problems({ count: 103, shown: '103' }) })
    expect(within(list).getAllByRole('listitem')).toHaveLength(100)
    expect(within(integrity()).getByText(m.integrity_more({ count: 3, shown: '3' }))).toBeTruthy()
  })
})
