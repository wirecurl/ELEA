import { cleanup, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Integrity, Restore, Snapshot, SnapshotChanges } from '@/lib/api/schema.gen'
import { formatBytes, formatDate, formatDateTime, formatExactTime, formatList } from '@/lib/format'
import { BACKUP_GUIDE } from '@/lib/product'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { idle } from '@/test/restore'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const admin = { ...me, isAdmin: true }
const intact: Integrity = { originals: 1200, checked: 1200, lastCheckedAt: '2026-12-22T03:00:00Z', problems: [] }
const saved = { snapshotsEnabled: true, trashDays: 30 }

type Handlers = Parameters<typeof mockApi>[0]

async function openBackups(patch?: (call: ApiCall) => Response | Promise<Response>, handlers: Handlers = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, admin),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/settings': () => json(200, saved),
    'GET /api/admin/snapshots': () => json(200, []),
    'GET /api/admin/restore': () => json(200, idle),
    'GET /api/admin/integrity': () => json(200, intact),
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
      'GET /api/admin/restore': () => json(200, idle),
      'GET /api/admin/integrity': () => json(200, intact),
    })
    const { user } = renderApp('/admin/backups')

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
    expect(await screen.findByText(m.snapshots_empty())).toBeTruthy()
    fail = false
    await user.click(screen.getByRole('button', { name: m.error_retry() }))

    expect(await screen.findByRole('switch', { name: m.settings_snapshots_label() })).toBeTruthy()
  })
})

const snapshot = (name: string, createdAt: string, size: number): Snapshot => ({
  name,
  createdAt,
  size,
  beforeRestore: false,
  beforeUpdate: false,
  contents: { photos: 1234, albums: 1, users: 3 },
})
const older = snapshot('elea-20261220T020000Z.sqlite', '2026-12-20T02:00:00Z', 48_200_000)
const newer = snapshot('elea-20261221T020000Z.sqlite', '2026-12-21T02:00:00Z', 48_500_000)
const made = snapshot('elea-20261222T091500Z.sqlite', '2026-12-22T09:15:00Z', 48_600_000)

const snapshotList = () => screen.getByRole('list', { name: m.snapshots_title() })
const makeSnapshot = () => screen.getByRole('button', { name: m.snapshots_create() })

const CONTENTS = '1,234 photos and videos · 1 album · 3 accounts'

describe('snapshots', () => {
  it('lists the snapshots with their time, contents and size and says where they are', async () => {
    await openBackups(undefined, { 'GET /api/admin/snapshots': () => json(200, [newer, older]) })

    await screen.findByRole('list', { name: m.snapshots_title() })
    const items = within(snapshotList()).getAllByRole('listitem')
    expect(items.map((item) => item.textContent)).toEqual([
      `${formatExactTime(newer.createdAt)}${CONTENTS} · ${formatBytes(newer.size)}${m.snapshot_go_back()}`,
      `${formatExactTime(older.createdAt)}${CONTENTS} · ${formatBytes(older.size)}${m.snapshot_go_back()}`,
    ])
    expect(screen.getByText(m.snapshots_files())).toBeTruthy()
  })

  it('offers no way back to one the server cannot read', async () => {
    await openBackups(undefined, { 'GET /api/admin/snapshots': () => json(200, [{ ...newer, contents: null }]) })

    expect(await screen.findByText(m.snapshot_unreadable(), { exact: false })).toBeTruthy()
    expect(within(snapshotList()).queryByRole('button')).toBeNull()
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

const unchanged: SnapshotChanges = {
  photosBack: 0,
  photosSince: 0,
  photosChanged: 0,
  photosTrashed: 0,
  photosLost: 0,
  albumsBack: 0,
  albumsUndone: 0,
  linksEnded: 0,
  sharesEnded: 0,
  devicesSignedOut: 0,
  membersBack: [],
  membersOut: [],
}

describe('going back to a snapshot', () => {
  const RESTORE = `/api/admin/snapshots/${older.name}/restore`
  const goBack = () =>
    screen.findByRole('button', { name: m.snapshot_go_back_to({ date: formatExactTime(older.createdAt) }) })
  const album = () => m.restore_album({ date: formatDate(older.createdAt) })

  /** A server that asks for a confirmation first and then goes from one state of the restore to the next. */
  function server(changes: SnapshotChanges, states: Restore[]) {
    let confirmed = false
    let started = false
    return {
      'GET /api/admin/snapshots': () => json(200, [newer, older]),
      [`GET /api/admin/snapshots/${older.name}/changes`]: () => json(200, changes),
      [`POST ${RESTORE}`]: () => {
        if (!confirmed) return apiError(403, 'confirmation_required')
        started = true
        return json(202, states[0])
      },
      'POST /api/me/confirmation': () => {
        confirmed = true
        return empty()
      },
      'GET /api/admin/restore': () => json(200, started ? (states.length > 1 ? states.shift() : states[0]) : idle),
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
      'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
      'GET /api/auth/oidc/providers': () => json(200, []),
    }
  }

  async function confirmPassword(user: ReturnType<typeof renderApp>['user']) {
    const dialog = await screen.findByRole('dialog', { name: m.confirm_title() })
    expect(within(dialog).getByText(m.confirm_reason_restore())).toBeTruthy()
    await user.type(within(dialog).getByLabelText(m.field_password()), 'correct horse battery')
    await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))
  }

  it('says in words what changes, asks for the password, shows how far it is and how to undo it', async () => {
    const running: Restore = { ...idle, state: 'checking', snapshot: older.name, checked: 3, toCheck: 4 }
    const done: Restore = {
      ...idle,
      state: 'done',
      snapshot: older.name,
      savedAs: newer.name,
      finishedAt: new Date().toISOString(),
    }
    const changes = { ...unchanged, photosBack: 12, photosSince: 1, photosLost: 2, devicesSignedOut: 1 }
    const { calls, user } = await openBackups(undefined, server(changes, [running, running, done]))

    await user.click(await goBack())
    const dialog = await screen.findByRole('dialog', {
      name: m.restore_title({ date: formatExactTime(older.createdAt) }),
    })
    await within(dialog).findByRole('list')
    expect(
      within(dialog)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual([
      m.restore_photos_back({ count: 12, shown: '12' }),
      m.restore_photos_lost({ count: 2, shown: '2' }),
      m.restore_photos_since({ count: 1, shown: '1', album: album() }),
      m.restore_devices({ count: 1, shown: '1' }),
    ])
    expect(within(dialog).getByText(m.restore_undo_hint())).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.restore_confirm() }))
    await confirmPassword(user)

    expect(
      await screen.findByRole('progressbar', { name: m.restore_checking_of({ checked: '3', total: '4' }) }),
    ).toBeTruthy()
    expect(screen.queryByRole('dialog')).toBeNull()
    expect((await goBack()).hasAttribute('disabled')).toBe(true)
    expect(calls.filter(({ path }) => path === RESTORE).map(({ body }) => body)).toEqual([
      { albumName: album() },
      { albumName: album() },
    ])
    expect(await screen.findByText(m.restore_done_title({ date: formatExactTime(older.createdAt) }))).toBeTruthy()
    expect(screen.getByRole('button', { name: m.restore_undo() })).toBeTruthy()
  })

  it('tells two made within a minute apart, and which was made before going back', async () => {
    const chosen = snapshot('elea-20261222T091500Z.sqlite', '2026-12-22T09:15:00Z', 48_600_000)
    const before = {
      ...snapshot('elea-20261222T091530Z-before-restore.sqlite', '2026-12-22T09:15:30Z', 48_600_000),
      beforeRestore: true,
    }
    const { user } = await openBackups(undefined, {
      ...server(unchanged, [idle]),
      'GET /api/admin/snapshots': () => json(200, [before, chosen]),
      [`GET /api/admin/snapshots/${before.name}/changes`]: () => json(200, unchanged),
    })

    await screen.findByRole('list', { name: m.snapshots_title() })
    const [first, second] = within(snapshotList()).getAllByRole('listitem')
    expect(first?.textContent).toContain(`${m.snapshot_before_restore()} · ${CONTENTS}`)
    expect(second?.textContent).not.toContain(m.snapshot_before_restore())
    const [undo, back] = within(snapshotList())
      .getAllByRole('button')
      .map((button) => button.getAttribute('aria-label'))
    expect(undo).not.toBe(back)

    await user.click(screen.getByRole('button', { name: undo ?? '' }))
    const dialog = await screen.findByRole('dialog', {
      name: m.restore_title({ date: formatExactTime(before.createdAt) }),
    })
    expect(within(dialog).getByText(m.snapshot_before_restore(), { exact: false })).toBeTruthy()
  })

  it('says which was made before an update, in the list and before going back', async () => {
    const before = {
      ...snapshot('elea-20261222T091530Z-before-update.sqlite', '2026-12-22T09:15:30Z', 48_600_000),
      beforeUpdate: true,
    }
    const { user } = await openBackups(undefined, {
      ...server(unchanged, [idle]),
      'GET /api/admin/snapshots': () => json(200, [before, older]),
      [`GET /api/admin/snapshots/${before.name}/changes`]: () => json(200, unchanged),
    })

    await screen.findByRole('list', { name: m.snapshots_title() })
    const [first, second] = within(snapshotList()).getAllByRole('listitem')
    expect(first?.textContent).toContain(`${m.snapshot_before_update()} · ${CONTENTS}`)
    expect(second?.textContent).not.toContain(m.snapshot_before_update())

    const goBackTo = m.snapshot_go_back_to({ date: formatExactTime(before.createdAt) })
    await user.click(screen.getByRole('button', { name: goBackTo }))
    expect(await screen.findByText(m.snapshot_before_update(), { exact: false, selector: 'span' })).toBeTruthy()
  })

  it('names who gets into the shared library again and who is out', async () => {
    const changes = { ...unchanged, membersBack: ['Ben'], membersOut: ['Cleo', 'Dora'] }
    const { user } = await openBackups(undefined, server(changes, [idle]))

    await user.click(await goBack())

    const lines = within(await screen.findByRole('list')).getAllByRole('listitem')
    expect(lines.map((item) => item.textContent)).toEqual([
      m.restore_members_back({ count: 1, names: 'Ben' }),
      m.restore_members_out({ count: 2, names: formatList(['Cleo', 'Dora']) }),
    ])
  })

  it('says when nothing differs, and changes nothing when it is cancelled', async () => {
    const { calls, user } = await openBackups(undefined, server(unchanged, [idle]))

    await user.click(await goBack())
    expect(await screen.findByText(m.restore_same())).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.ui_cancel() }))

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(calls.some(({ method }) => method === 'POST')).toBe(false)
  })

  it('cannot start while the comparison failed, and says why', async () => {
    const { user } = await openBackups(undefined, {
      ...server(unchanged, [idle]),
      [`GET /api/admin/snapshots/${older.name}/changes`]: () => apiError(409, 'snapshot_of_other_library'),
    })

    await user.click(await goBack())

    expect(await screen.findByText(m.error_snapshot_of_other_library())).toBeTruthy()
    expect(screen.getByRole('button', { name: m.restore_confirm() }).hasAttribute('disabled')).toBe(true)
  })

  it('says that another admin was faster', async () => {
    const { user } = await openBackups(undefined, {
      ...server(unchanged, [idle]),
      [`POST ${RESTORE}`]: () => apiError(409, 'restore_running'),
    })

    await user.click(await goBack())
    await screen.findByText(m.restore_same())
    await user.click(screen.getByRole('button', { name: m.restore_confirm() }))

    expect(await screen.findByText(m.error_restore_running())).toBeTruthy()
  })

  it('says that nothing changed when it failed', async () => {
    const failed: Restore = {
      ...idle,
      state: 'failed',
      snapshot: older.name,
      error: 'insufficient_storage',
      finishedAt: new Date().toISOString(),
    }
    await openBackups(undefined, { 'GET /api/admin/restore': () => json(200, failed) })

    expect(await screen.findByText(m.restore_failed_title())).toBeTruthy()
    expect(screen.getByText(m.error_insufficient_storage())).toBeTruthy()
  })

  it('no longer speaks of one that ended days ago', async () => {
    const done: Restore = { ...idle, state: 'done', snapshot: older.name, finishedAt: '2020-01-01T00:00:00Z' }
    await openBackups(undefined, {
      'GET /api/admin/restore': () => json(200, done),
      'GET /api/admin/snapshots': () => json(200, [older]),
    })

    await goBack()
    expect(screen.queryByText(m.restore_done_title({ date: formatExactTime(older.createdAt) }))).toBeNull()
  })

  it('explains when the server restarted in the middle', async () => {
    const states: Restore[] = [{ ...idle, state: 'switching', snapshot: older.name }, idle]
    await openBackups(undefined, {
      'GET /api/admin/restore': () => json(200, states.length > 1 ? states.shift() : states[0]),
    })

    expect(await screen.findByText(m.restore_interrupted_title())).toBeTruthy()
  })
})

describe('whether everything is safe', () => {
  const recent = { ...newer, createdAt: new Date(Date.now() - 60 * 60 * 1000).toISOString() }

  it('says when the last snapshot was, that the files are intact and that one disk is no backup', async () => {
    await openBackups(undefined, { 'GET /api/admin/snapshots': () => json(200, [recent, older]) })

    expect(await screen.findByText(m.backup_last_snapshot({ date: formatDateTime(recent.createdAt) }))).toBeTruthy()
    expect(screen.getByText(m.backup_last_snapshot_hint())).toBeTruthy()
    expect(await screen.findByText(m.backup_originals_ok())).toBeTruthy()
    expect(screen.getByText(m.backup_elsewhere())).toBeTruthy()
    expect(screen.getByRole('link', { name: m.backup_guide() }).getAttribute('href')).toBe(BACKUP_GUIDE)
  })

  it('warns when the last snapshot is old or there is none', async () => {
    const overdue = { ...older, createdAt: '2026-01-01T00:00:00Z' }
    let list = [overdue]
    const { user } = await openBackups(undefined, {
      'GET /api/admin/snapshots': () => json(200, list),
      'POST /api/admin/snapshots': () => json(201, made),
    })
    expect(await screen.findByText(m.backup_last_snapshot_old())).toBeTruthy()

    list = []
    await user.click(makeSnapshot())

    expect(await screen.findByText(m.backup_no_snapshot())).toBeTruthy()
  })

  it('says how many files were checked so far, and leads to the damaged ones', async () => {
    const problem = {
      sha256: 'a'.repeat(64),
      size: 1,
      problem: 'missing',
      checkedAt: '2026-12-22T03:00:00Z',
      verifiedAt: null,
    }
    let report: unknown = { ...intact, checked: 0, lastCheckedAt: null }
    await openBackups(undefined, { 'GET /api/admin/integrity': () => json(200, report) })
    expect(await screen.findByText(m.backup_originals_none())).toBeTruthy()

    cleanup()
    report = { ...intact, checked: 300 }
    await openBackups(undefined, { 'GET /api/admin/integrity': () => json(200, report) })
    expect(await screen.findByText(m.backup_originals_partly({ checked: '300', originals: '1,200' }))).toBeTruthy()

    cleanup()
    report = { ...intact, problems: [problem] }
    await openBackups(undefined, { 'GET /api/admin/integrity': () => json(200, report) })

    expect(await screen.findByText(m.integrity_problems({ count: 1, shown: '1' }))).toBeTruthy()
    expect(screen.getByRole('link', { name: m.backup_originals_details() }).getAttribute('href')).toBe(
      '/admin/integrity',
    )
  })
})
