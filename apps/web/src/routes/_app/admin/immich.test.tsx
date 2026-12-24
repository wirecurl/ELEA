import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { POLL_MS } from '@/components/admin/immich-sources-section'
import { formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const admin = { ...me, isAdmin: true }
const account = (id: string, username: string, name: string, change: object = {}) => ({
  id,
  username,
  name,
  isAdmin: false,
  disabled: false,
  createdAt: '2026-10-01T10:00:00Z',
  ...change,
})
const self = account(admin.id, admin.username, admin.name, { isAdmin: true })
const ben = account('01890a5d-ac96-774b-bcce-b302099a8201', 'ben', 'Ben Berg')
const cleo = account('01890a5d-ac96-774b-bcce-b302099a8202', 'cleo', 'Cleo Berg', { disabled: true })
const dora = account('01890a5d-ac96-774b-bcce-b302099a8203', 'dora', 'Dora Berg')

const idle = {
  state: 'idle',
  startedAt: '2026-12-21T02:00:00Z',
  finishedAt: '2026-12-21T02:40:00Z',
  total: 1300,
  imported: 1234,
  skipped: 20,
  failed: 2,
  lastError: 'asset 4f1e: Immich answered 500',
  stopped: false,
}
const source = (user: typeof self, change: object = {}) => ({
  id: `01890a5d-ac96-774b-bcce-${user.id.slice(-12)}`,
  baseUrl: 'http://192.168.1.5:2283/',
  user: { id: user.id, name: user.name },
  immichUserName: `${user.username}@example.org`,
  createdAt: '2026-12-01T10:00:00Z',
  import: idle,
  ...change,
})
const annas = source(self)
const neverRun = source(ben, {
  import: {
    ...idle,
    startedAt: null,
    finishedAt: null,
    total: null,
    imported: 0,
    skipped: 0,
    failed: 0,
    lastError: null,
  },
})

type Handlers = Parameters<typeof mockApi>[0]

async function openImmich(handlers: Handlers = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, admin),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/users': () => json(200, [self, ben, cleo, dora]),
    'GET /api/admin/immich-sources': () => json(200, [annas, neverRun]),
    'GET /api/admin/import-folder': () => json(200, { configured: false, open: false }),
    ...handlers,
  })
  const rendered = renderApp('/admin/immich')
  await screen.findByRole('heading', { name: m.immich_title() })
  return { calls, ...rendered }
}

const row = (name: string) =>
  waitFor(() => {
    const item = screen.getAllByRole('listitem').find((element) => within(element).queryByText(name))
    if (!item) throw new Error(`no row for ${name}`)
    return item
  })

const field = (dialog: HTMLElement, label: string) => within(dialog).getByLabelText<HTMLInputElement>(label)

async function openAdd(rendered: Awaited<ReturnType<typeof openImmich>>) {
  await screen.findByText(annas.user.name)
  await rendered.user.click(screen.getByRole('button', { name: m.immich_add() }))
  return screen.findByRole('dialog')
}

async function choose(rendered: Awaited<ReturnType<typeof openImmich>>, name: string, action: string) {
  await rendered.user.click(await screen.findByRole('button', { name: m.immich_actions({ name }) }))
  await rendered.user.click(await screen.findByRole('menuitem', { name: action }))
}

describe('Immich sources', () => {
  it('lists each source with its account, last run, counts and error', async () => {
    await openImmich()

    const anna = await row(annas.user.name)
    expect(
      within(anna).getByText(m.immich_account({ name: annas.immichUserName, url: annas.baseUrl }), { exact: false }),
    ).toBeTruthy()
    const run = m.immich_last_run({
      started: formatDateTime(idle.startedAt),
      finished: formatDateTime(idle.finishedAt),
    })
    expect(within(anna).getByText(run, { exact: false })).toBeTruthy()
    expect(
      within(anna).getByText(m.immich_counts({ imported: '1,234', skipped: '20', failed: '2' }), { exact: false }),
    ).toBeTruthy()
    expect(within(anna).getByText(idle.lastError)).toBeTruthy()
    const bens = await row(ben.name)
    expect(within(bens).getByText(m.immich_never_run(), { exact: false })).toBeTruthy()
    expect(within(bens).queryByText(m.immich_last_error())).toBeNull()
  })

  it('says when no account is imported and begins with a word', async () => {
    const { user } = await openImmich({ 'GET /api/admin/immich-sources': () => json(200, []) })

    expect(await screen.findByText(m.immich_empty())).toBeTruthy()
    await user.click(screen.getByText(m.immich_add()))
    expect(await screen.findByRole('dialog')).toBeTruthy()
  })

  it('is reached from the administration in the sidebar', async () => {
    mockApi({
      'GET /api/me': () => json(200, admin),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      'GET /api/admin/users': () => json(200, [self]),
      'GET /api/admin/invitations': () => json(200, []),
      'GET /api/admin/immich-sources': () => json(200, []),
      'GET /api/admin/import-folder': () => json(200, { configured: false, open: false }),
    })
    const { user, router } = renderApp('/admin/users')

    await user.click(await screen.findByRole('link', { name: m.nav_immich() }))

    expect(await screen.findByText(m.immich_empty())).toBeTruthy()
    expect(router.state.location.pathname).toBe('/admin/immich')
  })
})

describe('adding a source', () => {
  it('checks the fields before sending', async () => {
    const rendered = await openImmich()
    const dialog = await openAdd(rendered)

    await rendered.user.click(within(dialog).getByRole('button', { name: m.immich_add_submit() }))

    expect(within(dialog).getByText(m.immich_url_missing())).toBeTruthy()
    expect(within(dialog).getByText(m.immich_key_missing())).toBeTruthy()
    expect(within(dialog).getByText(m.immich_user_missing())).toBeTruthy()
    expect(field(dialog, m.immich_url()).getAttribute('aria-invalid')).toBe('true')
    expect(rendered.calls.filter((call) => call.method === 'POST')).toEqual([])
  })

  it('offers only enabled users without a source and adds one', async () => {
    let list = [annas, neverRun]
    const added = source(dora)
    const rendered = await openImmich({
      'GET /api/admin/immich-sources': () => json(200, list),
      'POST /api/admin/immich-sources': () => {
        list = [annas, neverRun, added]
        return json(201, added)
      },
    })
    const dialog = await openAdd(rendered)
    expect(field(dialog, m.immich_key()).type).toBe('password')

    await rendered.user.type(field(dialog, m.immich_url()), '  http://192.168.1.5:2283 ')
    await rendered.user.type(field(dialog, m.immich_key()), 'secret-key')
    await rendered.user.click(within(dialog).getByRole('combobox', { name: m.immich_user() }))
    const options = await screen.findAllByRole('option')
    expect(options.map((option) => option.textContent)).toEqual([`${dora.name} (${dora.username})`])
    await rendered.user.click(options[0])
    await rendered.user.click(within(dialog).getByRole('button', { name: m.immich_add_submit() }))

    expect(await screen.findByText(m.immich_added({ name: dora.name }))).toBeTruthy()
    expect(rendered.calls.find((call) => call.method === 'POST')?.body).toEqual({
      baseUrl: 'http://192.168.1.5:2283',
      apiKey: 'secret-key',
      userId: dora.id,
    })
    expect(await row(dora.name)).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('says so when everyone has a source already', async () => {
    const rendered = await openImmich({ 'GET /api/admin/users': () => json(200, [self, ben, cleo]) })
    const dialog = await openAdd(rendered)

    expect(within(dialog).getByText(m.immich_user_none())).toBeTruthy()
    expect(within(dialog).getByRole('button', { name: m.immich_add_submit() }).hasAttribute('disabled')).toBe(true)
  })

  it.each([
    ['immich_address_blocked', () => m.immich_url(), m.error_immich_address_blocked],
    ['immich_unreachable', () => m.immich_url(), m.error_immich_unreachable],
    ['invalid_immich_address', () => m.immich_url(), m.error_invalid_immich_address],
    ['immich_key_rejected', () => m.immich_key(), m.error_immich_key_rejected],
    ['invalid_immich_key', () => m.immich_key(), m.error_invalid_immich_key],
  ])('shows %s at its field', async (code, label, message) => {
    const rendered = await openImmich({
      'POST /api/admin/immich-sources': () => apiError(code === 'immich_unreachable' ? 502 : 400, code),
    })
    const dialog = await openAdd(rendered)
    await rendered.user.type(field(dialog, m.immich_url()), '169.254.169.254')
    await rendered.user.type(field(dialog, m.immich_key()), 'secret-key')
    await rendered.user.click(within(dialog).getByRole('combobox', { name: m.immich_user() }))
    await rendered.user.click(await screen.findByRole('option', { name: `${dora.name} (${dora.username})` }))

    await rendered.user.click(within(dialog).getByRole('button', { name: m.immich_add_submit() }))

    expect(await within(dialog).findByText(message())).toBeTruthy()
    expect(field(dialog, label()).getAttribute('aria-invalid')).toBe('true')
    expect(field(dialog, m.immich_key()).value).toBe('secret-key')
  })

  it.each([
    ['immich_source_exists', 409, m.error_immich_source_exists],
    ['immich_unsupported', 400, m.error_immich_unsupported],
  ])('shows %s in the dialog', async (code, status, message) => {
    const rendered = await openImmich({ 'POST /api/admin/immich-sources': () => apiError(status, code) })
    const dialog = await openAdd(rendered)
    await rendered.user.type(field(dialog, m.immich_url()), 'http://192.168.1.5:2283')
    await rendered.user.type(field(dialog, m.immich_key()), 'secret-key')
    await rendered.user.click(within(dialog).getByRole('combobox', { name: m.immich_user() }))
    await rendered.user.click(await screen.findByRole('option', { name: `${dora.name} (${dora.username})` }))

    await rendered.user.click(within(dialog).getByRole('button', { name: m.immich_add_submit() }))

    expect(await within(dialog).findByText(message())).toBeTruthy()
  })
})

describe('changing a source', () => {
  it('sends only what changed and keeps the key when left empty', async () => {
    const changed = { ...annas, baseUrl: 'http://192.168.1.6:2283/' }
    const rendered = await openImmich({
      [`PATCH /api/admin/immich-sources/${annas.id}`]: () => json(200, changed),
    })
    await choose(rendered, annas.user.name, m.immich_edit())
    const dialog = await screen.findByRole('dialog')
    const submit = within(dialog).getByRole('button', { name: m.immich_edit_submit() })
    expect(field(dialog, m.immich_url()).value).toBe(annas.baseUrl)
    expect(field(dialog, m.immich_key()).value).toBe('')
    expect(submit.hasAttribute('disabled')).toBe(true)

    await rendered.user.clear(field(dialog, m.immich_url()))
    await rendered.user.type(field(dialog, m.immich_url()), 'http://192.168.1.6:2283')
    await rendered.user.click(submit)

    expect(await screen.findByText(m.immich_saved({ name: annas.user.name }))).toBeTruthy()
    expect(rendered.calls.find((call) => call.method === 'PATCH')?.body).toEqual({ baseUrl: 'http://192.168.1.6:2283' })
  })

  it('shows a key of another Immich account at the key field', async () => {
    const rendered = await openImmich({
      [`PATCH /api/admin/immich-sources/${annas.id}`]: () => apiError(409, 'immich_account_changed'),
    })
    await choose(rendered, annas.user.name, m.immich_edit())
    const dialog = await screen.findByRole('dialog')

    await rendered.user.type(field(dialog, m.immich_key()), 'other-key')
    await rendered.user.click(within(dialog).getByRole('button', { name: m.immich_edit_submit() }))

    expect(await within(dialog).findByText(m.error_immich_account_changed())).toBeTruthy()
    expect(field(dialog, m.immich_key()).getAttribute('aria-invalid')).toBe('true')
    expect(rendered.calls.find((call) => call.method === 'PATCH')?.body).toEqual({ apiKey: 'other-key' })
  })
})

describe('deleting a source', () => {
  it('explains that imported assets stay, then deletes it', async () => {
    let list = [annas, neverRun]
    const rendered = await openImmich({
      'GET /api/admin/immich-sources': () => json(200, list),
      [`DELETE /api/admin/immich-sources/${annas.id}`]: () => {
        list = [neverRun]
        return empty()
      },
    })

    await choose(rendered, annas.user.name, m.immich_delete())
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText(m.immich_delete_description({ name: annas.user.name }))).toBeTruthy()
    await rendered.user.click(within(dialog).getByRole('button', { name: m.immich_delete() }))

    expect(await screen.findByText(m.immich_deleted({ name: annas.user.name }))).toBeTruthy()
    await waitFor(() => expect(screen.queryByText(annas.immichUserName, { exact: false })).toBeNull())
  })

  it('cancels without deleting', async () => {
    const rendered = await openImmich()

    await choose(rendered, annas.user.name, m.immich_delete())
    await rendered.user.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.ui_cancel() }),
    )

    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(rendered.calls.filter((call) => call.method === 'DELETE')).toEqual([])
  })
})

describe('running a source', () => {
  it('starts a run and follows it until it is done', async () => {
    const queued = { ...annas, import: { ...idle, state: 'queued' } }
    const done = {
      ...annas,
      import: { ...idle, startedAt: '2026-12-22T10:00:00Z', finishedAt: '2026-12-22T10:05:00Z', imported: 7 },
    }
    let list = [annas, neverRun]
    const rendered = await openImmich({
      'GET /api/admin/immich-sources': () => json(200, list),
      [`POST /api/admin/immich-sources/${annas.id}/run`]: () => {
        list = [queued, neverRun]
        return json(202, queued)
      },
    })
    const anna = await row(annas.user.name)

    await rendered.user.click(within(anna).getByRole('button', { name: m.immich_run() }))

    expect(await screen.findByText(m.immich_run_started({ name: annas.user.name }))).toBeTruthy()
    expect(within(await row(annas.user.name)).getByText(m.immich_state_queued())).toBeTruthy()
    expect(within(await row(annas.user.name)).queryByRole('button', { name: m.immich_run() })).toBeNull()
    expect(within(await row(annas.user.name)).getByRole('button', { name: m.immich_stop() })).toBeTruthy()
    list = [done, neverRun]
    await waitFor(
      () =>
        expect(
          screen.getByText(m.immich_counts({ imported: '7', skipped: '20', failed: '2' }), { exact: false }),
        ).toBeTruthy(),
      { timeout: POLL_MS * 2 },
    )
    expect(within(await row(annas.user.name)).queryByText(m.immich_state_queued())).toBeNull()
  })

  it('shows how far a run is through what Immich counted', async () => {
    const running = {
      ...annas,
      import: { ...idle, state: 'running', finishedAt: null, total: 5000, imported: 1000, skipped: 254, failed: 0 },
    }
    await openImmich({ 'GET /api/admin/immich-sources': () => json(200, [running, neverRun]) })
    const anna = await row(annas.user.name)

    expect(within(anna).getByText(m.immich_progress({ done: '1,254', total: '5,000' }))).toBeTruthy()
    const bar = within(anna).getByRole('progressbar', { name: m.immich_progress_label({ name: annas.user.name }) })
    expect(bar.getAttribute('aria-valuenow')).toBe('25')
    expect(within(await row(ben.name)).queryByRole('progressbar')).toBeNull()
  })

  it('shows no bar when Immich gave no total, and never more than all of it', async () => {
    const running = (total: number | null) => ({
      ...annas,
      import: { ...idle, state: 'running', finishedAt: null, total, imported: 12, skipped: 0, failed: 0 },
    })
    let list = [running(null)]
    await openImmich({ 'GET /api/admin/immich-sources': () => json(200, list) })
    const anna = await row(annas.user.name)
    expect(within(anna).queryByRole('progressbar')).toBeNull()
    expect(
      within(anna).getByText(m.immich_counts({ imported: '12', skipped: '0', failed: '0' }), { exact: false }),
    ).toBeTruthy()

    list = [running(10)]
    await waitFor(() => expect(screen.getByText(m.immich_progress({ done: '10', total: '10' }))).toBeTruthy(), {
      timeout: POLL_MS * 2,
    })
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('100')
  })

  it('stops a running run and says when it has stopped', async () => {
    const running = { ...annas, import: { ...idle, state: 'running', finishedAt: null } }
    const stopping = { ...running, import: { ...running.import, state: 'stopping' } }
    const stopped = { ...annas, import: { ...idle, finishedAt: '2026-12-21T02:10:00Z', stopped: true } }
    let list = [running, neverRun]
    const rendered = await openImmich({
      'GET /api/admin/immich-sources': () => json(200, list),
      [`POST /api/admin/immich-sources/${annas.id}/stop`]: () => {
        list = [stopping, neverRun]
        return json(200, stopping)
      },
    })

    await rendered.user.click(within(await row(annas.user.name)).getByRole('button', { name: m.immich_stop() }))

    expect(await screen.findByText(m.immich_stop_requested({ name: annas.user.name }))).toBeTruthy()
    const anna = await row(annas.user.name)
    expect(within(anna).getByText(m.immich_state_stopping())).toBeTruthy()
    expect(within(anna).getByRole('button', { name: m.immich_stop() }).hasAttribute('disabled')).toBe(true)
    list = [stopped, neverRun]
    const ended = m.immich_last_run_stopped({
      started: formatDateTime(idle.startedAt),
      finished: formatDateTime('2026-12-21T02:10:00Z'),
    })
    await waitFor(() => expect(screen.getByText(ended, { exact: false })).toBeTruthy(), { timeout: POLL_MS * 2 })
    expect(within(await row(annas.user.name)).getByRole('button', { name: m.immich_run() })).toBeTruthy()
  })

  it('takes a waiting run out of the queue', async () => {
    const queued = { ...annas, import: { ...idle, state: 'queued' } }
    const rendered = await openImmich({
      'GET /api/admin/immich-sources': () => json(200, [queued, neverRun]),
      [`POST /api/admin/immich-sources/${annas.id}/stop`]: () => json(200, annas),
    })

    await rendered.user.click(within(await row(annas.user.name)).getByRole('button', { name: m.immich_stop() }))

    expect(await screen.findByText(m.immich_stopped({ name: annas.user.name }))).toBeTruthy()
    expect(within(await row(annas.user.name)).getByRole('button', { name: m.immich_run() })).toBeTruthy()
  })

  it('reports a source that is gone when stopping it', async () => {
    const running = { ...annas, import: { ...idle, state: 'running', finishedAt: null } }
    const rendered = await openImmich({
      'GET /api/admin/immich-sources': () => json(200, [running, neverRun]),
      [`POST /api/admin/immich-sources/${annas.id}/stop`]: () => apiError(404, 'immich_source_not_found'),
    })

    await rendered.user.click(within(await row(annas.user.name)).getByRole('button', { name: m.immich_stop() }))

    expect(await screen.findByText(m.error_immich_source_not_found())).toBeTruthy()
  })

  it('does not ask again while nothing runs', async () => {
    const rendered = await openImmich()
    await row(annas.user.name)

    await new Promise((resolve) => setTimeout(resolve, POLL_MS + 500))

    expect(rendered.calls.filter((call) => call.path === '/api/admin/immich-sources')).toHaveLength(1)
  })
})

describe('the import folder', () => {
  const opened = () => screen.findByRole('switch', { name: m.import_folder_open() })

  it('says how to name one when the server has none', async () => {
    await openImmich()
    expect(await screen.findByText(m.import_folder_unset())).toBeTruthy()
    expect(screen.queryByRole('switch', { name: m.import_folder_open() })).toBeNull()
  })

  it('is opened to everyone', async () => {
    const { calls, user } = await openImmich({
      'GET /api/admin/import-folder': () => json(200, { configured: true, open: false }),
      'PATCH /api/admin/import-folder': () => json(200, { configured: true, open: true }),
    })
    const open = await opened()
    expect(open.getAttribute('aria-checked')).toBe('false')
    await user.click(open)
    await waitFor(() => expect(open.getAttribute('aria-checked')).toBe('true'))
    expect(calls.find(({ method }) => method === 'PATCH')?.body).toEqual({ open: true })
  })

  it('stays as it was when the server refuses', async () => {
    const { user } = await openImmich({
      'GET /api/admin/import-folder': () => json(200, { configured: true, open: true }),
      'PATCH /api/admin/import-folder': () => apiError(500, 'internal'),
    })
    await user.click(await opened())
    expect(await screen.findByText(m.error_internal())).toBeTruthy()
    expect((await opened()).getAttribute('aria-checked')).toBe('true')
  })
})
