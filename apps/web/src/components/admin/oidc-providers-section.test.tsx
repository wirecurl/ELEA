import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const REDIRECT_URI = 'https://photos.example.org/api/auth/oidc/callback'
const authentik = {
  id: '01890a5d-ac96-774b-bcce-b302099a8301',
  name: 'Authentik',
  issuer: 'https://auth.example.org/application/o/elea/',
  clientId: 'elea',
  enabled: true,
  linkedUsers: 2,
  createdAt: '2026-12-01T10:00:00Z',
}
const pocket = { ...authentik, id: '01890a5d-ac96-774b-bcce-b302099a8302', name: 'Pocket ID', enabled: false }

type Handlers = Parameters<typeof mockApi>[0]

async function openSignIn(handlers: Handlers = {}, redirectUri: string | null = REDIRECT_URI) {
  const calls = mockApi({
    'GET /api/me': () => json(200, { ...me, isAdmin: true }),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/oidc-providers': () => json(200, { redirectUri, providers: [authentik, pocket] }),
    ...handlers,
  })
  const rendered = renderApp('/admin/sign-in')
  await screen.findByRole('heading', { name: m.oidc_title() })
  return { calls, ...rendered }
}

const row = (name: string) =>
  waitFor(() => {
    const item = screen.getAllByRole('listitem').find((element) => within(element).queryByText(name))
    if (!item) throw new Error(`no row for ${name}`)
    return item
  })

const patches = (calls: ApiCall[]) => calls.filter((call) => call.method === 'PATCH')

describe('sign-in providers', () => {
  it('lists the providers and offers the redirect URI to copy', async () => {
    const { user } = await openSignIn()

    const first = await row('Authentik')
    expect(within(first).getByText(m.oidc_linked_users({ count: '2' }), { exact: false })).toBeTruthy()
    expect(within(first).queryByText(m.oidc_off())).toBeNull()
    expect(within(await row('Pocket ID')).getByText(m.oidc_off())).toBeTruthy()
    const uri = screen.getByLabelText<HTMLInputElement>(m.oidc_redirect_uri())
    expect(uri.value).toBe(REDIRECT_URI)

    await user.click(screen.getByRole('button', { name: m.ui_copy() }))
    expect(await screen.findByRole('button', { name: m.ui_copied() })).toBeTruthy()
    expect(await navigator.clipboard.readText()).toBe(REDIRECT_URI)
  })

  it('says why nothing can be added or turned on without the public address', async () => {
    await openSignIn({}, null)

    expect(await screen.findByText(m.oidc_public_url_missing())).toBeTruthy()
    expect(screen.getByRole('button', { name: m.oidc_add() }).hasAttribute('disabled')).toBe(true)
    expect(screen.queryByLabelText(m.oidc_redirect_uri())).toBeNull()
    const off = within(await row('Pocket ID')).getByRole('switch', { name: m.oidc_enabled({ name: 'Pocket ID' }) })
    expect(off.hasAttribute('data-disabled')).toBe(true)
  })

  it('begins with a word while there is none', async () => {
    const { user } = await openSignIn({
      'GET /api/admin/oidc-providers': () => json(200, { redirectUri: REDIRECT_URI, providers: [] }),
    })
    await user.click(await screen.findByText(m.oidc_add()))
    expect(await screen.findByRole('dialog')).toBeTruthy()
  })

  it('adds a provider after checking the fields, and shows what the server refused at its field', async () => {
    let answer = () => apiError(400, 'oidc_issuer_mismatch')
    const { calls, user } = await openSignIn({ 'POST /api/admin/oidc-providers': () => answer() })
    await user.click(screen.getByRole('button', { name: m.oidc_add() }))
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText(REDIRECT_URI, { exact: false })).toBeTruthy()

    await user.click(within(dialog).getByRole('button', { name: m.oidc_add_submit() }))
    for (const message of [
      m.oidc_name_missing(),
      m.oidc_issuer_missing(),
      m.oidc_client_id_missing(),
      m.oidc_client_secret_missing(),
    ]) {
      expect(within(dialog).getByText(message)).toBeTruthy()
    }
    expect(calls.some((call) => call.method === 'POST')).toBe(false)

    await user.type(within(dialog).getByLabelText(m.oidc_name()), ' Keycloak ')
    await user.type(within(dialog).getByLabelText(m.oidc_issuer()), 'https://sso.example.org/realms/home')
    await user.type(within(dialog).getByLabelText(m.oidc_client_id()), 'elea')
    await user.type(within(dialog).getByLabelText(m.oidc_client_secret()), 's3cret')
    await user.click(within(dialog).getByRole('button', { name: m.oidc_add_submit() }))

    const issuer = within(dialog).getByLabelText(m.oidc_issuer())
    await waitFor(() => expect(issuer.getAttribute('aria-invalid')).toBe('true'))
    expect(within(dialog).getByText(m.error_oidc_issuer_mismatch())).toBeTruthy()

    answer = () => json(201, { ...authentik, id: 'new', name: 'Keycloak', linkedUsers: 0 })
    await user.click(within(dialog).getByRole('button', { name: m.oidc_add_submit() }))

    expect(await screen.findByText(m.oidc_added({ name: 'Keycloak' }))).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(calls.filter((call) => call.method === 'POST').at(-1)?.body).toEqual({
      name: 'Keycloak',
      issuer: 'https://sso.example.org/realms/home',
      clientId: 'elea',
      clientSecret: 's3cret',
      enabled: true,
    })
  })

  it('sends only what changed, and keeps the stored secret unless a new one is entered', async () => {
    const { calls, user } = await openSignIn({
      'PATCH /api/admin/oidc-providers/01890a5d-ac96-774b-bcce-b302099a8301': (call) =>
        json(200, { ...authentik, ...Object(call.body) }),
    })
    await user.click(
      within(await row('Authentik')).getByRole('button', { name: m.oidc_actions({ name: 'Authentik' }) }),
    )
    await user.click(await screen.findByRole('menuitem', { name: m.oidc_edit() }))
    const dialog = await screen.findByRole('dialog')
    const submit = within(dialog).getByRole('button', { name: m.oidc_edit_submit() })

    expect(within(dialog).queryByLabelText(m.oidc_issuer())).toBeNull()
    expect(within(dialog).getByLabelText<HTMLInputElement>(m.oidc_client_secret()).value).toBe('')
    expect(within(dialog).getByText(m.oidc_client_secret_keep_hint())).toBeTruthy()
    expect(submit.hasAttribute('disabled')).toBe(true)

    const name = within(dialog).getByLabelText(m.oidc_name())
    await user.clear(name)
    await user.type(name, 'Home login')
    await user.click(submit)

    expect(await screen.findByText(m.oidc_saved({ name: 'Home login' }))).toBeTruthy()
    expect(patches(calls)[0]?.body).toEqual({ name: 'Home login' })
  })

  it('turns a provider off and on', async () => {
    const { calls, user } = await openSignIn({
      'PATCH /api/admin/oidc-providers/01890a5d-ac96-774b-bcce-b302099a8301': (call) =>
        json(200, { ...authentik, ...Object(call.body) }),
    })

    await user.click(
      within(await row('Authentik')).getByRole('switch', { name: m.oidc_enabled({ name: 'Authentik' }) }),
    )

    expect(await screen.findByText(m.oidc_turned_off({ name: 'Authentik' }))).toBeTruthy()
    expect(patches(calls)[0]?.body).toEqual({ enabled: false })
  })

  it('deletes a provider after asking, and says why the server refused', async () => {
    let answer = () => apiError(409, 'oidc_provider_in_use')
    const { calls, user } = await openSignIn({
      'DELETE /api/admin/oidc-providers/01890a5d-ac96-774b-bcce-b302099a8301': () => answer(),
    })
    const remove = async () => {
      await user.click(
        within(await row('Authentik')).getByRole('button', { name: m.oidc_actions({ name: 'Authentik' }) }),
      )
      await user.click(await screen.findByRole('menuitem', { name: m.oidc_delete() }))
      const confirm = await screen.findByRole('alertdialog')
      expect(within(confirm).getByText(m.oidc_delete_description({ name: 'Authentik' }))).toBeTruthy()
      await user.click(within(confirm).getByRole('button', { name: m.oidc_delete() }))
    }

    await remove()
    expect(await screen.findByText(m.error_oidc_provider_in_use())).toBeTruthy()

    answer = () => empty()
    await remove()
    expect(await screen.findByText(m.oidc_deleted({ name: 'Authentik' }))).toBeTruthy()
    expect(calls.filter((call) => call.method === 'DELETE')).toHaveLength(2)
  })
})
