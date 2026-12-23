import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const admin = { ...me, isAdmin: true }
const user = (id: string, username: string, name: string, change: object = {}) => ({
  id,
  username,
  name,
  isAdmin: false,
  disabled: false,
  createdAt: '2026-10-01T10:00:00Z',
  ...change,
})
const self = user(admin.id, admin.username, admin.name, { isAdmin: true })
const ben = user('01890a5d-ac96-774b-bcce-b302099a8201', 'ben', 'Ben Berg')
const cleo = user('01890a5d-ac96-774b-bcce-b302099a8202', 'cleo', 'Cleo Berg', { isAdmin: true, disabled: true })

type Handlers = Parameters<typeof mockApi>[0]

async function openUsers(handlers: Handlers = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, admin),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/users': () => json(200, [self, ben, cleo]),
    'GET /api/admin/invitations': () => json(200, []),
    ...handlers,
  })
  const rendered = renderApp('/admin/users')
  await screen.findByText(ben.name)
  return { calls, ...rendered }
}

const accounts = () => screen.getByRole('region', { name: m.users_title() })
const row = (name: string) => {
  const item = within(accounts())
    .getAllByRole('listitem')
    .find((element) => within(element).queryByText(name))
  if (!item) throw new Error(`no row for ${name}`)
  return item
}

async function choose(rendered: Awaited<ReturnType<typeof openUsers>>, name: string, action: string) {
  await rendered.user.click(screen.getByRole('button', { name: m.users_actions({ name }) }))
  await rendered.user.click(await screen.findByRole('menuitem', { name: action }))
  return screen.findByRole('alertdialog')
}

describe('accounts', () => {
  it('lists every account with its rights', async () => {
    await openUsers()

    expect(within(row(self.name)).getByText(m.users_you())).toBeTruthy()
    expect(within(row(self.name)).getByText(m.users_admin())).toBeTruthy()
    expect(within(row(ben.name)).getByText(ben.username)).toBeTruthy()
    expect(within(row(ben.name)).queryByText(m.users_admin())).toBeNull()
    expect(within(row(cleo.name)).getByText(m.users_disabled())).toBeTruthy()
  })

  it('offers the same with a right click', async () => {
    const { user: actor } = await openUsers()

    await actor.pointer({ keys: '[MouseRight]', target: row(ben.name) })
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual([
      m.users_promote(),
      m.users_disable(),
    ])
    await actor.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    expect(fireEvent.contextMenu(row(self.name))).toBe(true)
  })

  it('offers no changes to the own account', async () => {
    await openUsers()

    expect(screen.queryByRole('button', { name: m.users_actions({ name: self.name }) })).toBeNull()
    expect(screen.getByRole('button', { name: m.users_actions({ name: ben.name }) })).toBeTruthy()
  })

  it('offers what fits each account', async () => {
    const { user: actor } = await openUsers()

    await actor.click(screen.getByRole('button', { name: m.users_actions({ name: cleo.name }) }))
    const items = (await screen.findAllByRole('menuitem')).map((item) => item.textContent)
    expect(items).toEqual([m.users_demote(), m.users_enable()])
  })

  it.each([
    ['promote', m.users_promote, { isAdmin: true }, m.users_promoted],
    ['disable', m.users_disable, { disabled: true }, m.users_disable_done],
  ])('can %s an account after asking', async (_, action, update, done) => {
    const rendered = await openUsers({
      [`PATCH /api/admin/users/${ben.id}`]: () => json(200, { ...ben, ...update }),
    })

    const dialog = await choose(rendered, ben.name, action())
    await rendered.user.click(within(dialog).getByRole('button', { name: action() }))

    expect(await screen.findByText(done({ name: ben.name }))).toBeTruthy()
    expect(rendered.calls.find((call) => call.method === 'PATCH')?.body).toEqual(update)
    const expectedBadge = 'isAdmin' in update ? m.users_admin() : m.users_disabled()
    await waitFor(() => expect(within(row(ben.name)).getByText(expectedBadge)).toBeTruthy())
  })

  it('explains what disabling does before it happens', async () => {
    const rendered = await openUsers()

    const dialog = await choose(rendered, ben.name, m.users_disable())

    expect(within(dialog).getByText(m.users_disable_description({ name: ben.name }))).toBeTruthy()
    await rendered.user.click(within(dialog).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(rendered.calls.filter((call) => call.method === 'PATCH')).toEqual([])
  })

  it('enables and demotes', async () => {
    let current = cleo
    const rendered = await openUsers({
      [`PATCH /api/admin/users/${cleo.id}`]: (call) => {
        current = { ...current, ...Object(call.body) }
        return json(200, current)
      },
    })

    let dialog = await choose(rendered, cleo.name, m.users_enable())
    await rendered.user.click(within(dialog).getByRole('button', { name: m.users_enable() }))
    expect(await screen.findByText(m.users_enable_done({ name: cleo.name }))).toBeTruthy()

    dialog = await choose(rendered, cleo.name, m.users_demote())
    await rendered.user.click(within(dialog).getByRole('button', { name: m.users_demote() }))
    expect(await screen.findByText(m.users_demoted({ name: cleo.name }))).toBeTruthy()

    expect(rendered.calls.filter((call) => call.method === 'PATCH').map((call) => call.body)).toEqual([
      { disabled: false },
      { isAdmin: false },
    ])
    expect(within(row(cleo.name)).queryByText(m.users_admin())).toBeNull()
    expect(within(row(cleo.name)).queryByText(m.users_disabled())).toBeNull()
  })

  it('explains the last administrator and reloads the list', async () => {
    let listed = 0
    const rendered = await openUsers({
      'GET /api/admin/users': () => {
        listed += 1
        return json(200, [self, { ...ben, isAdmin: true }])
      },
      [`PATCH /api/admin/users/${ben.id}`]: () => apiError(409, 'last_admin'),
    })

    const dialog = await choose(rendered, ben.name, m.users_demote())
    await rendered.user.click(within(dialog).getByRole('button', { name: m.users_demote() }))

    expect(await screen.findByText(m.error_last_admin())).toBeTruthy()
    await waitFor(() => expect(listed).toBe(2))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
  })

  it('offers to try again when the accounts cannot be loaded', async () => {
    let fail = true
    mockApi({
      'GET /api/me': () => json(200, admin),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      'GET /api/admin/users': () => (fail ? new Response('<html></html>', { status: 200 }) : json(200, [self, ben])),
      'GET /api/admin/invitations': () => json(200, []),
    })
    const { user: actor } = renderApp('/admin/users')

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
    fail = false
    await actor.click(screen.getByRole('button', { name: m.error_retry() }))

    expect(await screen.findByText(ben.name)).toBeTruthy()
  })
})

const memberInvitation = {
  id: '01890a5d-ac96-774b-bcce-b302099a8301',
  admin: false,
  createdBy: admin.id,
  createdAt: '2026-12-20T09:00:00Z',
  expiresAt: '2026-12-27T09:00:00Z',
}
const adminInvitation = {
  ...memberInvitation,
  id: '01890a5d-ac96-774b-bcce-b302099a8302',
  admin: true,
  createdBy: null,
  createdAt: '2026-12-21T09:00:00Z',
}
const created = {
  id: '01890a5d-ac96-774b-bcce-b302099a8303',
  url: 'https://photos.example.org/invite/k3v9-token',
  expiresAt: '2026-12-29T12:00:00Z',
}

const invitationsRegion = () => screen.getByRole('region', { name: m.invitations_title() })
const shownExpiry = (dialog: HTMLElement) =>
  within(dialog).getByRole('combobox', { name: m.invitation_new_expiry() }).querySelector('[data-slot=select-value]')
    ?.textContent

describe('invitations', () => {
  it('lists the open invitations', async () => {
    await openUsers({ 'GET /api/admin/invitations': () => json(200, [memberInvitation, adminInvitation]) })

    const items = await within(invitationsRegion()).findAllByRole('listitem')
    expect(
      items.map((item) => within(item).getByText(/./, { selector: '[data-slot=item-title]' }).textContent),
    ).toEqual([m.invitations_member(), m.invitations_admin()])
    const [member] = items
    if (!member) throw new Error('no invitation listed')
    const expires = formatDateTime(memberInvitation.expiresAt)
    expect(within(member).getByText(m.invitations_expires({ date: expires }), { exact: false })).toBeTruthy()
    expect(
      within(member).getByText(m.invitations_created({ date: formatDateTime(memberInvitation.createdAt) }), {
        exact: false,
      }),
    ).toBeTruthy()
  })

  it('names each withdraw button after its invitation, even when they expire together', async () => {
    await openUsers({ 'GET /api/admin/invitations': () => json(200, [memberInvitation, adminInvitation]) })

    const expires = formatDateTime(memberInvitation.expiresAt)
    expect(
      await screen.findByRole('button', {
        name: m.invitations_withdraw_label({ role: m.invitations_member(), expires }),
      }),
    ).toBeTruthy()
    expect(
      screen.getByRole('button', { name: m.invitations_withdraw_label({ role: m.invitations_admin(), expires }) }),
    ).toBeTruthy()
  })

  it('says when there are none', async () => {
    await openUsers()
    expect(await within(invitationsRegion()).findByText(m.invitations_empty())).toBeTruthy()
  })

  it('creates a member invitation for a week and shows its link once', async () => {
    let invitations: object[] = []
    const rendered = await openUsers({
      'GET /api/admin/invitations': () => json(200, invitations),
      'POST /api/admin/invitations': () => {
        invitations = [memberInvitation]
        return json(201, created)
      },
    })

    await rendered.user.click(screen.getByRole('button', { name: m.invitations_create() }))
    const dialog = await screen.findByRole('dialog')
    expect(shownExpiry(dialog)).toBe(m.invitation_new_expiry_week())
    await rendered.user.click(within(dialog).getByRole('button', { name: m.invitation_new_submit() }))

    const link = await within(dialog).findByLabelText<HTMLInputElement>(m.invitation_link())
    expect(link.value).toBe(created.url)
    expect(
      within(dialog).getByText(m.invitation_created_once({ expires: formatDateTime(created.expiresAt) })),
    ).toBeTruthy()
    expect(rendered.calls.find((call) => call.method === 'POST')?.body).toEqual({ admin: false, expiresInHours: 168 })

    await rendered.user.click(within(dialog).getByRole('button', { name: m.invitation_copy() }))
    expect(await within(dialog).findByRole('button', { name: m.invitation_copied() })).toBeTruthy()
    expect(await navigator.clipboard.readText()).toBe(created.url)

    await rendered.user.click(within(dialog).getByRole('button', { name: m.invitation_done() }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(within(invitationsRegion()).getByText(m.invitations_member())).toBeTruthy()
    await rendered.user.click(screen.getByRole('button', { name: m.invitations_create() }))
    const again = await screen.findByRole('dialog')
    expect(within(again).queryByLabelText(m.invitation_link())).toBeNull()
    expect(within(again).getByRole('button', { name: m.invitation_new_submit() })).toBeTruthy()
  })

  it('creates an administrator invitation for 30 days', async () => {
    const rendered = await openUsers({ 'POST /api/admin/invitations': () => json(201, created) })

    await rendered.user.click(screen.getByRole('button', { name: m.invitations_create() }))
    const dialog = await screen.findByRole('dialog')
    await rendered.user.click(within(dialog).getByRole('radio', { name: m.invitations_admin() }))
    await rendered.user.click(within(dialog).getByRole('combobox', { name: m.invitation_new_expiry() }))
    await rendered.user.click(await screen.findByRole('option', { name: m.invitation_new_expiry_month() }))
    expect(shownExpiry(dialog)).toBe(m.invitation_new_expiry_month())
    await rendered.user.click(within(dialog).getByRole('button', { name: m.invitation_new_submit() }))

    expect(await within(dialog).findByLabelText(m.invitation_link())).toBeTruthy()
    expect(rendered.calls.find((call) => call.method === 'POST')?.body).toEqual({ admin: true, expiresInHours: 720 })
  })

  it('explains a server without a public address', async () => {
    const rendered = await openUsers({ 'POST /api/admin/invitations': () => apiError(409, 'public_url_missing') })

    await rendered.user.click(screen.getByRole('button', { name: m.invitations_create() }))
    const dialog = await screen.findByRole('dialog')
    await rendered.user.click(within(dialog).getByRole('button', { name: m.invitation_new_submit() }))

    expect(await within(dialog).findByText(m.error_public_url_missing())).toBeTruthy()
    expect(within(dialog).getByRole('button', { name: m.invitation_new_submit() })).toBeTruthy()
  })

  it('says when the link cannot be copied', async () => {
    const rendered = await openUsers({ 'POST /api/admin/invitations': () => json(201, created) })
    vi.spyOn(navigator.clipboard, 'writeText').mockRejectedValue(new DOMException('denied', 'NotAllowedError'))

    await rendered.user.click(screen.getByRole('button', { name: m.invitations_create() }))
    const dialog = await screen.findByRole('dialog')
    await rendered.user.click(within(dialog).getByRole('button', { name: m.invitation_new_submit() }))
    await rendered.user.click(await within(dialog).findByRole('button', { name: m.invitation_copy() }))

    expect(await screen.findByText(m.invitation_copy_failed())).toBeTruthy()
    expect(within(dialog).queryByRole('button', { name: m.invitation_copied() })).toBeNull()
  })

  it('withdraws an invitation after asking', async () => {
    let invitations = [memberInvitation, adminInvitation]
    const rendered = await openUsers({
      'GET /api/admin/invitations': () => json(200, invitations),
      [`DELETE /api/admin/invitations/${memberInvitation.id}`]: () => {
        invitations = [adminInvitation]
        return empty()
      },
    })
    const label = m.invitations_withdraw_label({
      role: m.invitations_member(),
      expires: formatDateTime(memberInvitation.expiresAt),
    })

    await rendered.user.click(await screen.findByRole('button', { name: label }))
    const dialog = await screen.findByRole('alertdialog')
    expect(within(dialog).getByText(m.invitations_withdraw_description())).toBeTruthy()
    await rendered.user.click(within(dialog).getByRole('button', { name: m.invitations_withdraw() }))

    expect(await screen.findByText(m.invitations_withdrawn())).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('button', { name: label })).toBeNull())
    expect(within(invitationsRegion()).getAllByRole('listitem')).toHaveLength(1)
  })

  it('updates the list when the invitation is already gone', async () => {
    let invitations = [memberInvitation]
    const rendered = await openUsers({
      'GET /api/admin/invitations': () => json(200, invitations),
      [`DELETE /api/admin/invitations/${memberInvitation.id}`]: () => {
        invitations = []
        return apiError(404, 'invitation_not_found')
      },
    })
    const label = m.invitations_withdraw_label({
      role: m.invitations_member(),
      expires: formatDateTime(memberInvitation.expiresAt),
    })

    await rendered.user.click(await screen.findByRole('button', { name: label }))
    await rendered.user.click(
      within(await screen.findByRole('alertdialog')).getByRole('button', { name: m.invitations_withdraw() }),
    )

    expect(await screen.findByText(m.invitations_gone())).toBeTruthy()
    expect(await within(invitationsRegion()).findByText(m.invitations_empty())).toBeTruthy()
  })

  it('offers to try again when the invitations cannot be loaded', async () => {
    let fail = true
    const rendered = await openUsers({
      'GET /api/admin/invitations': () =>
        fail ? new Response('<html></html>', { status: 200 }) : json(200, [memberInvitation]),
    })

    expect(await within(invitationsRegion()).findByText(m.error_invalid_response())).toBeTruthy()
    fail = false
    await rendered.user.click(within(invitationsRegion()).getByRole('button', { name: m.error_retry() }))

    expect(await within(invitationsRegion()).findByText(m.invitations_member())).toBeTruthy()
  })
})
