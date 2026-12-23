import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Export } from '@/lib/api/schema.gen'
import { formatBytes, formatDate, formatDay, formatDayRange } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { ben, personal, shared } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const preparing: Export = {
  id: '01890a5d-ac96-774b-bcce-b302099a8090',
  libraryId: personal.id,
  state: 'preparing',
  createdAt: '2026-12-22T10:00:00Z',
  expiresAt: null,
  photos: 1500,
  size: 0,
  missing: 0,
  parts: [],
  error: null,
}
const ready: Export = {
  ...preparing,
  state: 'ready',
  expiresAt: '2027-01-21T10:00:00Z',
  size: 12_000_000_000,
  parts: [
    { number: 1, photos: 1200, size: 10_000_000_000, from: '2019-05-01', to: '2024-02-28', downloaded: true },
    { number: 2, photos: 299, size: 1_900_000_000, from: '2024-03-01', to: '2024-03-01', downloaded: false },
    { number: 3, photos: 1, size: 100_000_000, from: null, to: null, downloaded: false },
  ],
}

type Handlers = Parameters<typeof mockApi>[0]

async function openAccount(handlers: Handlers = {}, libraries = [personal, shared]) {
  const calls = mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
    'GET /api/libraries': () => json(200, libraries),
    ...shellApi(),
    'GET /api/users': () => json(200, [ben]),
    'GET /api/me/contribution-rules': () => json(200, { rules: [] }),
    'GET /api/devices': () => json(200, []),
    'GET /api/me/deleted-files': () => json(200, { count: 0 }),
    'GET /api/me/notice-settings': () => json(200, { trashed: true }),
    'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
    'GET /api/auth/oidc/providers': () => json(200, []),
    'GET /api/exports': () => json(200, []),
    ...handlers,
  })
  const rendered = renderApp('/account')
  const section = await screen.findByRole('region', { name: m.export_title() })
  await within(section).findByRole('button', { name: m.export_prepare() })
  return { calls, section, ...rendered }
}

describe('taking everything along', () => {
  it('prepares the chosen library in parts of the chosen size', async () => {
    let exports: Export[] = []
    const { calls, section, user } = await openAccount({
      'GET /api/exports': () => json(200, exports),
      'POST /api/exports': () => {
        exports = [{ ...preparing, libraryId: shared.id }]
        return json(202, exports[0])
      },
    })
    expect(within(section).getByText(m.export_holds_originals())).toBeTruthy()

    await user.click(within(section).getByRole('combobox', { name: m.scope_label() }))
    await user.click(await screen.findByRole('option', { name: 'Family' }))
    await user.click(within(section).getByRole('combobox', { name: m.export_part_size() }))
    await user.click(await screen.findByRole('option', { name: formatBytes(2_000_000_000) }))
    await user.click(within(section).getByRole('button', { name: m.export_prepare() }))

    expect(await within(section).findByText(m.export_preparing({ name: 'Family' }))).toBeTruthy()
    expect(calls.find(({ method }) => method === 'POST')?.body).toEqual({
      libraryId: shared.id,
      partBytes: 2_000_000_000,
    })
    expect(within(section).getByRole('button', { name: m.export_prepare() }).hasAttribute('disabled')).toBe(true)
  })

  it('asks for no library when there is only one', async () => {
    const { section } = await openAccount({}, [personal])

    expect(within(section).queryByRole('combobox', { name: m.scope_label() })).toBeNull()
  })

  it('shows the parts once they are ready, what each holds and which were downloaded', async () => {
    const exports = [[preparing], [ready]]
    const { section } = await openAccount({
      'GET /api/exports': () => json(200, exports.length > 1 ? exports.shift() : exports[0]),
    })
    expect(within(section).getByText(m.export_preparing({ name: m.library_personal() }))).toBeTruthy()

    const list = await within(section).findByRole(
      'list',
      { name: m.export_parts({ name: m.library_personal() }) },
      { timeout: 5000 },
    )

    const parts = within(list).getAllByRole('listitem')
    expect(parts).toHaveLength(3)
    const periods = [formatDayRange('2019-05-01', '2024-02-28'), formatDay('2024-03-01'), m.export_undated()]
    periods.forEach((period, index) => expect(parts[index]?.textContent).toContain(period))
    expect(parts.map((part) => part.textContent?.includes(m.export_downloaded()))).toEqual([true, false, false])
    const link = within(list).getByRole('link', {
      name: m.export_download_part({ part: m.export_part({ number: '2', total: '3' }) }),
    })
    expect(link.getAttribute('href')).toBe(`/api/exports/${ready.id}/parts/2`)
    expect(link.hasAttribute('download')).toBe(true)
    expect(within(section).getByText(m.export_moment({ date: formatDate(ready.createdAt) }))).toBeTruthy()
    expect(within(section).getByText(m.export_until({ date: formatDate('2027-01-21T10:00:00Z') }))).toBeTruthy()
    expect(within(section).getByText(m.export_replaces())).toBeTruthy()
  })

  it('names files that are missing', async () => {
    const { section } = await openAccount({ 'GET /api/exports': () => json(200, [{ ...ready, missing: 2 }]) })

    expect(await within(section).findByText(m.export_missing({ count: 2, shown: '2' }))).toBeTruthy()
  })

  it('hides the export of a library the user left', async () => {
    const { section } = await openAccount(
      { 'GET /api/exports': () => json(200, [{ ...ready, libraryId: shared.id }]) },
      [personal],
    )

    expect(within(section).queryByRole('list', { name: /Family/ })).toBeNull()
    expect(within(section).queryByRole('link')).toBeNull()
  })

  it('says why it could not be prepared, until that is dismissed', async () => {
    let exports: Export[] = [{ ...preparing, state: 'failed', error: 'insufficient_storage' }]
    const { calls, section, user } = await openAccount({
      'GET /api/exports': () => json(200, exports),
      [`DELETE /api/exports/${preparing.id}`]: () => {
        exports = []
        return empty()
      },
    })
    expect(await within(section).findByText(m.error_insufficient_storage())).toBeTruthy()

    await user.click(within(section).getByRole('button', { name: m.export_dismiss() }))

    await waitFor(() => expect(within(section).queryByRole('alert')).toBeNull())
    expect(calls.some(({ method }) => method === 'DELETE')).toBe(true)
  })

  it('removes the parts after asking', async () => {
    let exports = [ready]
    const { section, user } = await openAccount({
      'GET /api/exports': () => json(200, exports),
      [`DELETE /api/exports/${ready.id}`]: () => {
        exports = []
        return empty()
      },
    })

    await user.click(await within(section).findByRole('button', { name: m.export_delete() }))
    const dialog = await screen.findByRole('alertdialog', { name: m.export_delete_title() })
    await user.click(within(dialog).getByRole('button', { name: m.export_delete() }))

    await waitFor(() => expect(within(section).queryByRole('list', { name: /Personal/ })).toBeNull())
  })

  it('says why the server refused', async () => {
    const { section, user } = await openAccount({ 'POST /api/exports': () => apiError(409, 'export_running') })

    await user.click(within(section).getByRole('button', { name: m.export_prepare() }))

    expect(await screen.findByText(m.error_export_running())).toBeTruthy()
  })
})
