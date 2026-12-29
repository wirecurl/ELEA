import { screen, waitFor, within } from '@testing-library/react'
import type { UserEvent } from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { dateOfDay, expiryOf, localDay } from '@/lib/album-links'
import type { AlbumLink } from '@/lib/api/schema.gen'
import { formatDate, formatDay } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { albumOf } from '@/test/albums'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { me, noGuests, renderApp, shellApi } from '@/test/app'
import { personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const album = albumOf({
  id: '01890a5d-ac96-774b-bcce-b302099a8100',
  name: 'Summer',
  createdAt: '2026-01-01T00:00:00Z',
})
const grandma: AlbumLink = {
  id: '01890a5d-ac96-774b-bcce-b302099a8300',
  label: 'Grandma',
  createdAt: '2026-12-01T10:00:00Z',
  expiresAt: '2099-01-31T22:59:59Z',
  hasPassword: true,
  allowDownloads: false,
  originals: false,
  access: 'view',
}
const open: AlbumLink = {
  id: '01890a5d-ac96-774b-bcce-b302099a8301',
  label: null,
  createdAt: '2026-11-01T10:00:00Z',
  expiresAt: null,
  hasPassword: false,
  allowDownloads: true,
  originals: false,
  access: 'view',
}
const TOKEN = 'k3J9q0bW6yLx2Pz5Rt8Uv1Hs4Dg7Fj0Ac3Eb6Ni9Ml2'
const LINKS = `/api/albums/${album.id}/links`

function linksApi(links: () => AlbumLink[], overrides: Record<string, Parameters<typeof mockApi>[0][string]> = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/albums': () => json(200, [album]),
    [`GET /api/albums/${album.id}/assets?offset=0&limit=200`]: () => json(200, { items: [], hasMore: false }),
    [`GET ${LINKS}`]: () => json(200, links()),
    ...overrides,
  })
}

const callsTo = (calls: ApiCall[], method: string) =>
  calls
    .filter((call) => call.method === method && call.path.startsWith(LINKS))
    .map(({ path, body }) => ({ path, body }))

async function openLinks() {
  const rendered = renderApp(`/albums/${album.id}`)
  await rendered.user.click(await screen.findByRole('button', { name: m.album_share() }))
  return { ...rendered, dialog: await screen.findByRole('dialog') }
}

/** Asks for a new link by the plus, which comes before the button of an empty list. */
const askNew = async (user: UserEvent, dialog: HTMLElement) => {
  const [plus] = await within(dialog).findAllByRole('button', { name: m.link_new() })
  await user.click(plus ?? dialog)
}

/** Does what the menu of a link offers. */
const choose = async (user: UserEvent, dialog: HTMLElement, link: string, entry: string) => {
  await user.click(await within(dialog).findByRole('button', { name: m.link_actions({ link }) }))
  await user.click(await screen.findByRole('menuitem', { name: entry }))
}

describe('album links', () => {
  it('lists the links with what they allow', async () => {
    linksApi(() => [grandma, open])
    const { dialog } = await openLinks()

    expect(within(dialog).getByText(new RegExp(m.links_edited()))).toBeTruthy()
    const [first, second] = await within(dialog).findAllByRole('listitem')
    if (!first || !second) throw new Error('two links expected')
    expect(within(first).getByText('Grandma')).toBeTruthy()
    expect(within(first).getByText(m.link_has_password())).toBeTruthy()
    expect(within(first).queryByText(m.link_has_downloads())).toBeNull()
    expect(
      within(first).getByText(new RegExp(m.link_expires({ date: formatDate(grandma.expiresAt ?? '') }))),
    ).toBeTruthy()
    expect(within(second).getByText(m.link_unnamed({ date: formatDate(open.createdAt) }))).toBeTruthy()
    expect(within(second).getByText(new RegExp(m.link_never_expires()))).toBeTruthy()
    expect(within(second).getByText(m.link_has_downloads())).toBeTruthy()
  })

  it('says of a link that gives originals that they tell the place', async () => {
    linksApi(() => [{ ...open, originals: true }])
    const { dialog } = await openLinks()
    expect(await within(dialog).findByText(m.link_has_originals())).toBeTruthy()
    expect(within(dialog).queryByText(m.link_has_downloads())).toBeNull()
  })

  it('gives files without the place unless the owner chooses the originals', async () => {
    const calls = linksApi(() => [], {
      [`POST ${LINKS}`]: () => json(201, { link: open, token: TOKEN, url: null }),
    })
    const { user, dialog } = await openLinks()
    for (const chosen of [m.link_files_bare(), m.link_files_originals()]) {
      await askNew(user, dialog)
      expect(within(dialog).queryByRole('radio', { name: chosen })).toBeNull()
      await user.click(within(dialog).getByRole('switch', { name: m.link_downloads_toggle() }))
      const bare = await within(dialog).findByRole('radio', { name: m.link_files_bare() })
      expect(bare.getAttribute('aria-checked')).toBe('true')
      await user.click(within(dialog).getByRole('radio', { name: chosen }))
      await user.click(within(dialog).getByRole('button', { name: m.link_create() }))
      await user.click(await within(dialog).findByRole('button', { name: m.invitation_done() }))
    }
    expect(callsTo(calls, 'POST').map((call) => call.body)).toMatchObject([
      { allowDownloads: true, originals: false },
      { allowDownloads: true, originals: true },
    ])
  })

  it('takes the originals from a link', async () => {
    const calls = linksApi(() => [{ ...open, originals: true }], {
      [`PATCH ${LINKS}/${open.id}`]: () => json(200, open),
    })
    const { user, dialog } = await openLinks()
    await choose(user, dialog, m.link_unnamed({ date: formatDate(open.createdAt) }), m.link_edit())
    const originals = await within(dialog).findByRole('radio', { name: m.link_files_originals() })
    expect(originals.getAttribute('aria-checked')).toBe('true')
    await user.click(within(dialog).getByRole('radio', { name: m.link_files_bare() }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))
    await waitFor(() => expect(callsTo(calls, 'PATCH').map((call) => call.body)).toEqual([{ originals: false }]))
  })

  it('offers no choice of the files where the server only gives originals', async () => {
    const calls = linksApi(() => [], {
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing: 8 }),
      [`POST ${LINKS}`]: () => json(201, { link: open, token: TOKEN, url: null }),
    })
    const { user, dialog } = await openLinks()
    await askNew(user, dialog)
    await user.click(within(dialog).getByRole('switch', { name: m.link_downloads_toggle() }))
    expect(within(dialog).getByText(m.link_downloads_description())).toBeTruthy()
    expect(within(dialog).queryByRole('radio', { name: m.link_files_bare() })).toBeNull()
    await user.click(within(dialog).getByRole('button', { name: m.link_create() }))
    await waitFor(() => expect(callsTo(calls, 'POST')).toHaveLength(1))
    expect(callsTo(calls, 'POST')[0]?.body).not.toHaveProperty('originals')
  })

  it('tells on the page of the album how many there are and how many have expired, and leads to them', async () => {
    linksApi(() => [grandma, open, { ...open, id: 'old', expiresAt: '2026-11-30T22:59:59Z' }])
    const { user } = renderApp(`/albums/${album.id}`)
    const text = `${m.album_links({ count: 3, shown: '3' })} · ${m.album_links_expired({ shown: '1' })}`
    await user.click(await screen.findByRole('button', { name: text }))
    expect(await within(await screen.findByRole('dialog')).findAllByRole('listitem')).toHaveLength(3)
  })

  it('says nothing of links on the page of an album without any', async () => {
    const calls = linksApi(() => [])
    renderApp(`/albums/${album.id}`)
    await waitFor(() => expect(callsTo(calls, 'GET')).toHaveLength(1))
    await screen.findByRole('button', { name: m.album_share() })
    expect(screen.queryByRole('button', { name: m.album_links({ count: 0, shown: '0' }) })).toBeNull()
  })

  it('marks the links that expire soon, not those that have expired', async () => {
    const inDays = (days: number) => new Date(Date.now() + days * 24 * 60 * 60 * 1000).toISOString()
    linksApi(() => [
      { ...grandma, expiresAt: inDays(3) },
      { ...open, expiresAt: inDays(20) },
      { ...open, id: '01890a5d-ac96-774b-bcce-b302099a8302', expiresAt: inDays(-1) },
      { ...open, id: '01890a5d-ac96-774b-bcce-b302099a8303' },
    ])
    const { dialog } = await openLinks()
    const links = await within(dialog).findAllByRole('listitem')
    expect(links.map((link) => within(link).queryByText(m.link_expires_soon()) !== null)).toEqual([
      true,
      false,
      false,
      false,
    ])
  })

  it('suggests an expiry for a new link, which can be turned off', async () => {
    const calls = linksApi(() => [], {
      [`POST ${LINKS}`]: () => json(201, { link: grandma, token: TOKEN, url: null }),
    })
    const { user, dialog } = await openLinks()
    const now = new Date()
    const suggested = localDay(new Date(now.getFullYear(), now.getMonth(), now.getDate() + 30))
    const make = async (change?: () => Promise<void>) => {
      await askNew(user, dialog)
      await change?.()
      await user.click(within(dialog).getByRole('button', { name: m.link_create() }))
      await user.click(await within(dialog).findByRole('button', { name: m.invitation_done() }))
    }

    await make(async () => {
      expect(within(dialog).getByLabelText(m.link_expiry(), { exact: false }).textContent).toBe(formatDay(suggested))
      expect(within(dialog).getByText(m.link_expiry_suggested())).toBeTruthy()
    })
    await make(async () => {
      await user.click(within(dialog).getByRole('switch', { name: m.link_expires_toggle() }))
      expect(within(dialog).queryByText(m.link_expiry_suggested())).toBeNull()
    })
    expect(callsTo(calls, 'POST').map((call) => call.body)).toMatchObject([
      { expiresAt: expiryOf(suggested) },
      { expiresAt: null },
    ])
  })

  it('creates a link with a password and shows its address once', async () => {
    let links: AlbumLink[] = []
    const created = { ...grandma, label: null, expiresAt: null }
    const calls = linksApi(() => links, {
      [`POST ${LINKS}`]: () => {
        links = [created]
        return json(201, { link: created, token: TOKEN, url: null })
      },
    })
    const { user, dialog } = await openLinks()
    expect(await within(dialog).findByText(m.links_empty())).toBeTruthy()

    await askNew(user, dialog)
    await user.click(within(dialog).getByRole('switch', { name: m.link_expires_toggle() }))
    await user.click(within(dialog).getByRole('switch', { name: m.link_password_toggle() }))
    await user.type(within(dialog).getByLabelText(m.link_password()), 'short')
    await user.click(within(dialog).getByRole('button', { name: m.link_create() }))
    expect(await within(dialog).findByText(m.account_password_too_short({ min: '10' }))).toBeTruthy()
    expect(callsTo(calls, 'POST')).toEqual([])

    await user.type(within(dialog).getByLabelText(m.link_password()), ' but longer')
    await user.click(within(dialog).getByRole('button', { name: m.link_create() }))

    const address = await within(dialog).findByLabelText(m.link_url())
    expect(address).toHaveProperty('value', `${window.location.origin}/s/${TOKEN}`)
    expect(callsTo(calls, 'POST')).toEqual([
      {
        path: LINKS,
        body: {
          label: null,
          expiresAt: null,
          password: 'short but longer',
          allowDownloads: false,
          originals: false,
          access: 'view',
        },
      },
    ])
    await user.click(within(dialog).getByRole('button', { name: m.ui_copy() }))
    expect(await navigator.clipboard.readText()).toBe(`${window.location.origin}/s/${TOKEN}`)

    await user.click(within(dialog).getByRole('button', { name: m.invitation_done() }))
    expect(await within(dialog).findByText(m.link_unnamed({ date: formatDate(created.createdAt) }))).toBeTruthy()
    expect(within(dialog).queryByText(TOKEN)).toBeNull()
  })

  it('shows the address the server knows people reach it at', async () => {
    linksApi(() => [], {
      [`POST ${LINKS}`]: () => json(201, { link: open, token: TOKEN, url: `https://photos.example/s/${TOKEN}` }),
    })
    const { user, dialog } = await openLinks()
    await askNew(user, dialog)
    await user.click(within(dialog).getByRole('button', { name: m.link_create() }))
    expect(await within(dialog).findByLabelText(m.link_url())).toHaveProperty(
      'value',
      `https://photos.example/s/${TOKEN}`,
    )
  })

  it('leads from an empty list to the first link, and from a full one only by the plus', async () => {
    let links: AlbumLink[] = []
    linksApi(() => links, {
      [`POST ${LINKS}`]: () => {
        links = [grandma]
        return json(201, { link: grandma, token: TOKEN, url: null })
      },
    })
    const { user, dialog } = await openLinks()
    await within(dialog).findByText(m.links_empty())
    const [plus, first] = within(dialog).getAllByRole('button', { name: m.link_new() })
    expect([plus?.textContent, first?.textContent]).toEqual(['', m.link_new()])
    await user.click(first ?? dialog)
    await user.click(within(dialog).getByRole('button', { name: m.link_create() }))
    await user.click(await within(dialog).findByRole('button', { name: m.invitation_done() }))
    await within(dialog).findByText('Grandma')
    expect(within(dialog).getByRole('button', { name: m.link_new() }).textContent).toBe('')
  })

  it('keeps the form with the reason when the server refuses it', async () => {
    linksApi(() => [], { [`POST ${LINKS}`]: () => apiError(400, 'invalid_link_expiry') })
    const { user, dialog } = await openLinks()
    await askNew(user, dialog)
    await user.click(within(dialog).getByRole('button', { name: m.link_create() }))
    expect(await within(dialog).findByText(m.error_invalid_link_expiry())).toBeTruthy()
    expect(within(dialog).getByRole('button', { name: m.link_create() })).toBeTruthy()
  })

  it('changes only what was changed, and a day picked in the calendar', async () => {
    const calls = linksApi(() => [grandma], {
      [`PATCH ${LINKS}/${grandma.id}`]: () => json(200, grandma),
    })
    const { user, dialog } = await openLinks()

    await choose(user, dialog, 'Grandma', m.link_edit())
    expect(within(dialog).getByLabelText(m.link_password())).toHaveProperty('value', '')
    await user.click(within(dialog).getByRole('switch', { name: m.link_downloads_toggle() }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))
    expect(await screen.findByText(m.link_saved())).toBeTruthy()

    await choose(user, dialog, 'Grandma', m.link_edit())
    await user.click(within(dialog).getByLabelText(m.link_expiry()))
    const shown = (await screen.findByRole('grid')).getAttribute('aria-label')
    const saved = dateOfDay(localDay(new Date(grandma.expiresAt ?? '')))
    const day = new Date(saved.getFullYear(), saved.getMonth() + 1, 15)
    await user.click(await screen.findByRole('button', { name: /next month/i }))
    await waitFor(() => expect(screen.getByRole('grid').getAttribute('aria-label')).not.toBe(shown))
    const fifteenth = within(screen.getByRole('grid'))
      .getAllByRole('button')
      .find((button) => button.textContent === '15' && !button.closest('[data-outside=true]'))
    if (!fifteenth) throw new Error('no 15th in the calendar')
    await user.click(fifteenth)
    await user.click(within(dialog).getByRole('switch', { name: m.link_password_toggle() }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))

    await waitFor(() => expect(callsTo(calls, 'PATCH')).toHaveLength(2))
    expect(callsTo(calls, 'PATCH').map((call) => call.body)).toEqual([
      { allowDownloads: true },
      { expiresAt: expiryOf(localDay(day)), password: null },
    ])
  })

  it('says that a link has expired, until another day is picked for it', async () => {
    const now = new Date()
    const expired = { ...grandma, expiresAt: new Date(now.getFullYear(), now.getMonth() - 1, 15).toISOString() }
    const calls = linksApi(() => [expired], { [`PATCH ${LINKS}/${grandma.id}`]: () => json(200, expired) })
    const { user, dialog } = await openLinks()
    await choose(user, dialog, 'Grandma', m.link_edit())
    expect(within(dialog).getByText(m.link_expiry_over())).toBeTruthy()

    await user.click(within(dialog).getByLabelText(m.link_expiry()))
    await user.click(await screen.findByRole('button', { name: /today/i }))
    expect(within(dialog).queryByText(m.link_expiry_over())).toBeNull()
    expect(within(dialog).getByText(m.link_expiry_description())).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))
    await waitFor(() =>
      expect(callsTo(calls, 'PATCH').map((call) => call.body)).toEqual([{ expiresAt: expiryOf(localDay(now)) }]),
    )
  })

  it('keeps what was typed when the link was revoked meanwhile, and says so only there', async () => {
    let links = [grandma, open]
    linksApi(() => links, {
      [`PATCH ${LINKS}/${grandma.id}`]: () => {
        links = [open]
        return apiError(404, 'link_not_found')
      },
    })
    const { user, dialog } = await openLinks()
    await choose(user, dialog, 'Grandma', m.link_edit())
    await user.type(within(dialog).getByLabelText(m.link_label()), ' and Ben')
    await user.type(within(dialog).getByLabelText(m.link_password()), 'another secret')
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))

    expect(await within(dialog).findByText(m.link_gone())).toBeTruthy()
    expect(within(dialog).getByLabelText(m.link_label())).toHaveProperty('value', 'Grandma and Ben')
    expect(within(dialog).getByLabelText(m.link_password())).toHaveProperty('value', 'another secret')

    await user.click(within(dialog).getByRole('button', { name: m.link_back() }))
    await waitFor(() => expect(within(dialog).getAllByRole('listitem')).toHaveLength(1))
    await askNew(user, dialog)
    expect(within(dialog).queryByText(m.link_gone())).toBeNull()
  })

  it('changes and revokes a link from its context menu', async () => {
    linksApi(() => [grandma, open])
    const { user, dialog } = await openLinks()

    const link = await within(dialog).findByText('Grandma')
    await user.pointer({ keys: '[MouseRight]', target: link })
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual([
      m.link_edit(),
      m.link_revoke(),
    ])
    await user.click(screen.getByRole('menuitem', { name: m.link_revoke() }))
    const confirm = await screen.findByRole('alertdialog', { name: m.link_revoke_title() })
    await user.click(within(confirm).getByRole('button', { name: m.ui_cancel() }))
    await user.pointer({ keys: '[MouseRight]', target: link })
    await user.click(await screen.findByRole('menuitem', { name: m.link_edit() }))
    expect(await screen.findByRole('heading', { name: m.link_edit_title() })).toBeTruthy()
  })

  it('revokes a link once confirmed, and says so when it was gone already', async () => {
    let links = [grandma, open]
    const calls = linksApi(() => links, {
      [`DELETE ${LINKS}/${grandma.id}`]: () => {
        links = [open]
        return empty()
      },
      [`DELETE ${LINKS}/${open.id}`]: () => apiError(404, 'link_not_found'),
    })
    const { user, dialog } = await openLinks()

    await choose(user, dialog, 'Grandma', m.link_revoke())
    const confirm = await screen.findByRole('alertdialog')
    await user.click(within(confirm).getByRole('button', { name: m.link_revoke() }))
    expect(await screen.findByText(m.link_revoked())).toBeTruthy()
    await waitFor(() => expect(within(dialog).queryByText('Grandma')).toBeNull())

    const unnamed = m.link_unnamed({ date: formatDate(open.createdAt) })
    await choose(user, dialog, unnamed, m.link_revoke())
    await user.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.link_revoke() }))
    expect(await screen.findByText(m.link_gone())).toBeTruthy()
    expect(callsTo(calls, 'DELETE').map((call) => call.path)).toEqual([`${LINKS}/${grandma.id}`, `${LINKS}/${open.id}`])
  })

  const guestsAllowed = { 'GET /api/guest-files?limit=1': () => json(200, { ...noGuests, enabled: true }) }

  it('lets guests add, and offers no downloads where the album is not shown', async () => {
    const calls = linksApi(
      () => [
        { ...open, access: 'viewAndAdd' },
        { ...grandma, access: 'add' },
      ],
      {
        ...guestsAllowed,
        [`POST ${LINKS}`]: () => json(201, { link: { ...grandma, access: 'add' }, token: TOKEN, url: null }),
      },
    )
    const { user, dialog } = await openLinks()
    const [both, only] = await within(dialog).findAllByRole('listitem')
    if (!both || !only) throw new Error('two links expected')
    expect(within(both).getByText(m.link_adds())).toBeTruthy()
    expect(within(only).getByText(m.link_only_adds())).toBeTruthy()
    expect(within(dialog).queryByText(m.guests_disabled())).toBeNull()

    await askNew(user, dialog)
    expect(within(dialog).getByRole('radio', { name: m.link_access_view() }).getAttribute('aria-checked')).toBe('true')
    await user.click(within(dialog).getByRole('switch', { name: m.link_downloads_toggle() }))
    await user.click(within(dialog).getByRole('radio', { name: m.link_access_add() }))
    expect(within(dialog).queryByRole('switch', { name: m.link_downloads_toggle() })).toBeNull()
    expect(within(dialog).queryByText(m.guests_disabled())).toBeNull()
    await user.click(within(dialog).getByRole('button', { name: m.link_create() }))

    await within(dialog).findByLabelText(m.link_url())
    expect(callsTo(calls, 'POST')[0]?.body).toMatchObject({ access: 'add', allowDownloads: false })
  })

  it('says in the list that a link for adding takes nothing while the server does not', async () => {
    linksApi(() => [open, { ...grandma, access: 'add' }])
    const { dialog } = await openLinks()
    expect(await within(dialog).findByText(m.link_only_adds())).toBeTruthy()
    expect(await within(dialog).findByText(m.guests_disabled())).toBeTruthy()
  })

  it('says nothing of guests in the list of links that only show', async () => {
    linksApi(() => [grandma, open])
    const { user, dialog } = await openLinks()
    await within(dialog).findAllByRole('listitem')
    // The form says it, so by then the answer about guests is there.
    await askNew(user, dialog)
    expect(await within(dialog).findByText(m.guests_disabled())).toBeTruthy()
    await user.click(within(dialog).getByRole('button', { name: m.link_back() }))
    await within(dialog).findAllByRole('listitem')
    expect(within(dialog).queryByText(m.guests_disabled())).toBeNull()
  })

  it('says who can allow it while the server takes nothing from guests', async () => {
    linksApi(() => [])
    const { user, dialog } = await openLinks()
    await askNew(user, dialog)

    expect(await within(dialog).findByText(m.guests_disabled())).toBeTruthy()
    expect(within(dialog).getByRole('radio', { name: m.link_access_both() }).getAttribute('aria-disabled')).toBe('true')
    expect(within(dialog).queryByRole('link', { name: m.guests_enable_open() })).toBeNull()
  })

  it('leads an admin to the switch, and lets a link keep what it allows', async () => {
    const calls = linksApi(() => [{ ...open, access: 'viewAndAdd' }], {
      'GET /api/me': () => json(200, { ...me, isAdmin: true }),
      'GET /api/admin/guest-uploads': () => json(200, { enabled: false, toolsConfined: true }),
    })
    const { router, user, dialog } = await openLinks()
    await choose(user, dialog, m.link_unnamed({ date: formatDate(open.createdAt) }), m.link_edit())
    const both = await within(dialog).findByRole('radio', { name: m.link_access_both() })
    expect(both.getAttribute('aria-checked')).toBe('true')
    expect(both.getAttribute('aria-disabled')).not.toBe('true')

    await user.click(within(dialog).getByRole('link', { name: m.guests_enable_open() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/admin/guests'))
    expect(callsTo(calls, 'PATCH')).toEqual([])
  })

  it('offers nothing of it for an album that fills itself', async () => {
    linksApi(() => [], {
      ...guestsAllowed,
      'GET /api/albums': () => json(200, [{ ...album, smart: true }]),
      [`GET /api/albums/${album.id}/criteria`]: () => apiError(404, 'album_not_found'),
    })
    const { user, dialog } = await openLinks()
    await askNew(user, dialog)
    expect(within(dialog).getByRole('switch', { name: m.link_downloads_toggle() })).toBeTruthy()
    expect(within(dialog).queryByRole('radio')).toBeNull()
  })
})
