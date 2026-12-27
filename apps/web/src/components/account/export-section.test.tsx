import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Export } from '@/lib/api/schema.gen'
import { formatBytes, formatDate, formatDay, formatDayRange } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { lockInAnotherTab } from '@/test/other-tab'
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
  includesHidden: false,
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
      includeHidden: false,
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

    const list = await within(section).findByRole('list', { name: m.export_parts({ name: m.library_personal() }) })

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

  describe('with what the user hides', () => {
    const locked: Export = { ...preparing, state: 'locked', includesHidden: true, photos: 0 }
    let open: boolean
    let exports: Export[]
    const handlers: Handlers = {
      'GET /api/exports': () => json(200, open ? exports : exports.map(() => locked)),
      'POST /api/me/confirmation': () => {
        open = true
        return empty()
      },
      'DELETE /api/hidden/open': () => {
        open = false
        return empty()
      },
    }
    beforeEach(() => {
      open = false
      exports = [{ ...ready, includesHidden: true }]
    })
    const confirm = async (user: Awaited<ReturnType<typeof openAccount>>['user']) => {
      const dialog = await screen.findByRole('dialog', { name: m.confirm_title() })
      expect(within(dialog).getByText(m.export_confirm_reason())).toBeTruthy()
      await user.type(within(dialog).getByLabelText(m.field_password()), 'correct horse')
      await user.click(within(dialog).getByRole('button', { name: m.confirm_submit() }))
    }

    it('takes it along only when asked, after a confirmation', async () => {
      exports = []
      const { calls, section, user } = await openAccount({
        ...handlers,
        'POST /api/exports': () => {
          if (!open) return apiError(403, 'confirmation_required')
          exports = [{ ...preparing, includesHidden: true }]
          return json(202, exports[0])
        },
      })
      const choice = within(section).getByRole('checkbox', { name: m.export_include_hidden() })
      expect(choice.getAttribute('aria-checked')).toBe('false')
      expect(within(section).getByText(m.export_include_hidden_hint())).toBeTruthy()

      await user.click(choice)
      await user.click(within(section).getByRole('button', { name: m.export_prepare() }))
      await confirm(user)

      expect(await within(section).findByText(m.export_preparing({ name: m.library_personal() }))).toBeTruthy()
      expect(screen.queryByText(m.error_confirmation_required())).toBeNull()
      const sent = calls.filter(({ method, path }) => method === 'POST' && path === '/api/exports')
      expect(sent.map(({ body }) => body)).toEqual(
        Array(2).fill({ libraryId: personal.id, partBytes: 10_000_000_000, includeHidden: true }),
      )
      expect(calls.find(({ path }) => path === '/api/me/confirmation')?.body).toEqual({
        password: 'correct horse',
        purpose: 'hidden',
      })
    })

    it('tells nothing of it until it is unlocked, and locks it when the page is left', async () => {
      const { router, section, user } = await openAccount({
        ...handlers,
        'GET /api/trash?offset=0&limit=200': () => json(200, { assets: [], hasMore: false }),
      })
      const name = m.library_personal()
      expect(await within(section).findByText(m.export_locked({ name }))).toBeTruthy()
      expect(within(section).queryByText(m.export_ready({ name }))).toBeNull()

      await user.click(within(section).getByRole('button', { name: m.hidden_unlock() }))
      await confirm(user)
      expect(await within(section).findByText(m.export_ready({ name }))).toBeTruthy()

      await user.click(screen.getByRole('link', { name: m.nav_trash() }))
      await screen.findByText(m.trash_empty_title())
      expect(open).toBe(false)
      router.history.back()
      expect(await screen.findByText(m.export_locked({ name }))).toBeTruthy()
    })

    it('locks it when the browser leaves or reloads the page', async () => {
      const { calls, section, user } = await openAccount(handlers)
      const name = m.library_personal()
      const closed = () => calls.filter(({ path }) => path === '/api/hidden/open').length
      await within(section).findByText(m.export_locked({ name }))
      window.dispatchEvent(new Event('pagehide'))
      expect(closed()).toBe(0)

      await user.click(within(section).getByRole('button', { name: m.hidden_unlock() }))
      await confirm(user)
      await within(section).findByText(m.export_ready({ name }))
      window.dispatchEvent(new Event('pagehide'))

      expect(await within(section).findByText(m.export_locked({ name }))).toBeTruthy()
      expect(within(section).queryByText(m.export_ready({ name }))).toBeNull()
      await waitFor(() => expect(closed()).toBe(1))
      expect(open).toBe(false)
    })

    it('locks it with another tab', async () => {
      open = true
      const { calls, section } = await openAccount(handlers)
      const name = m.library_personal()
      await within(section).findByText(m.export_ready({ name }))

      open = false
      lockInAnotherTab()

      expect(await within(section).findByText(m.export_locked({ name }))).toBeTruthy()
      expect(calls.filter(({ path }) => path === '/api/hidden/open')).toEqual([])
    })

    it('can be removed while it is locked', async () => {
      const { calls, section, user } = await openAccount({
        ...handlers,
        [`DELETE /api/exports/${ready.id}`]: () => {
          exports = []
          return empty()
        },
      })
      await user.click(await within(section).findByRole('button', { name: m.export_delete() }))
      await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.export_delete() }))

      await waitFor(() => expect(within(section).queryByText(m.export_locked_hint())).toBeNull())
      expect(calls.some(({ path }) => path === '/api/me/confirmation')).toBe(false)
    })
  })
})
