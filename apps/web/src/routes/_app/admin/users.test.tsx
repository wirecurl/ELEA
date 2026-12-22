import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'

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
    'GET /api/admin/users': () => json(200, [self, ben, cleo]),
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
      'GET /api/admin/users': () => (fail ? new Response('<html></html>', { status: 200 }) : json(200, [self, ben])),
    })
    const { user: actor } = renderApp('/admin/users')

    expect(await screen.findByText(m.error_invalid_response())).toBeTruthy()
    fail = false
    await actor.click(screen.getByRole('button', { name: m.error_retry() }))

    expect(await screen.findByText(ben.name)).toBeTruthy()
  })
})
