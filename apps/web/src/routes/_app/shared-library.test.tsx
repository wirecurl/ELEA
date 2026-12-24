import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { MAX_RULES } from '@/components/shared-library/contribution-rules'
import type { ContributionRule, Library, SharedLibraryInvitation } from '@/lib/api/schema.gen'
import { formatDate, formatDay } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { ben, personal, shared } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const carla = { id: '01890a5d-ac96-774b-bcce-b302099a8061', name: 'Carla' }
const dora = { id: '01890a5d-ac96-774b-bcce-b302099a8062', name: 'Dora' }
const self = { id: me.id, name: me.name }
const alone: Library = { ...shared, members: [self] }

const invitation = (
  user: SharedLibraryInvitation['user'],
  invitedBy: SharedLibraryInvitation['invitedBy'],
): SharedLibraryInvitation => ({
  id: `01890a5d-ac96-774b-bcce-b30209${user.id.slice(-6)}`,
  user,
  invitedBy,
  createdAt: '2026-12-20T10:00:00Z',
})
const received = invitation(self, ben)

type Handlers = Parameters<typeof mockApi>[0]
type User = ReturnType<typeof renderApp>['user']

const accountShown = () => screen.findByRole('heading', { level: 1, name: m.nav_account() })

/** A list the server answers with `before` until `change` passes a response through, then with `after`. */
function changing(before: unknown, after: unknown) {
  let changed = false
  return {
    get: () => json(200, changed ? after : before),
    change: (response: Response) => {
      changed = true
      return response
    },
  }
}

/** What the account page asks for besides the shared library, for a user who has set nothing up. */
const accountPage = {
  'GET /api/presets': () => json(200, []),
  'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
  'GET /api/devices': () => json(200, []),
  'GET /api/me/deleted-files': () => json(200, { count: 0 }),
  'GET /api/exports': () => json(200, []),
  'GET /api/me/notice-settings': () => json(200, { trashed: true }),
  'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
  'GET /api/auth/oidc/providers': () => json(200, []),
}

async function openAccount(handlers: Handlers = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, me),
    ...accountPage,
    'GET /api/libraries': () => json(200, [personal, shared]),
    ...shellApi(),
    'GET /api/users': () => json(200, [self, ben, carla, dora]),
    'GET /api/me/contribution-rules': () => json(200, { rules: [] }),
    ...handlers,
  })
  const rendered = renderApp('/account')
  await accountShown()
  return { calls, ...rendered }
}

const section = () => screen.getByRole('region', { name: m.shared_title() })
const dialog = () => screen.findByRole('dialog')
const sent = (calls: ReturnType<typeof mockApi>, method: string, path: string) =>
  calls.filter((call) => call.method === method && call.path === path).map((call) => call.body)

describe('creating the shared library', () => {
  it('creates it under the given name when there is none', async () => {
    const libraries = changing([personal], [personal, alone])
    const { calls, user } = await openAccount({
      'GET /api/libraries': libraries.get,
      'POST /api/libraries/shared': () => libraries.change(json(201, alone)),
    })

    expect(await within(section()).findByText(m.shared_none_title())).toBeTruthy()
    await user.click(within(section()).getByRole('button', { name: m.shared_create() }))
    await user.type(within(await dialog()).getByLabelText(m.name()), ' Family {Enter}')

    expect(await screen.findByText(m.shared_created({ name: 'Family' }))).toBeTruthy()
    expect(sent(calls, 'POST', '/api/libraries/shared')).toEqual([{ name: 'Family' }])
    expect(await within(section()).findByRole('heading', { level: 3, name: 'Family' })).toBeTruthy()
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('keeps the name when another user created one first', async () => {
    const { user } = await openAccount({
      'GET /api/libraries': () => json(200, [personal]),
      'POST /api/libraries/shared': () => apiError(409, 'shared_library_exists'),
    })

    await user.click(await within(section()).findByRole('button', { name: m.shared_create() }))
    await user.type(within(await dialog()).getByLabelText(m.name()), 'Family{Enter}')

    expect(await screen.findByText(m.error_shared_library_exists())).toBeTruthy()
    expect(within(await dialog()).getByLabelText<HTMLInputElement>(m.name()).value).toBe('Family')
  })
})

describe('an invitation into the shared library', () => {
  it('joins it on accepting', async () => {
    const libraries = changing([personal], [personal, shared])
    const invitations = changing([received], [])
    const { calls, user } = await openAccount({
      'GET /api/libraries': libraries.get,
      'GET /api/libraries/shared/invitations': invitations.get,
      [`POST /api/libraries/shared/invitations/${received.id}/accept`]: () =>
        invitations.change(libraries.change(json(200, shared))),
    })

    const item = await within(section()).findByRole('listitem')
    expect(within(item).getByText(m.shared_invited_you({ name: ben.name }))).toBeTruthy()
    expect(within(item).getByText(m.shared_invited_on({ date: formatDate(received.createdAt) }))).toBeTruthy()
    await user.click(within(item).getByRole('button', { name: m.shared_accept() }))

    expect(await screen.findByText(m.shared_joined())).toBeTruthy()
    expect(await within(section()).findByRole('heading', { level: 3, name: 'Family' })).toBeTruthy()
    expect(sent(calls, 'POST', `/api/libraries/shared/invitations/${received.id}/accept`)).toHaveLength(1)
  })

  it('offers to create one after declining', async () => {
    const invitations = changing([received], [])
    const { calls, user } = await openAccount({
      'GET /api/libraries': () => json(200, [personal]),
      'GET /api/libraries/shared/invitations': invitations.get,
      [`POST /api/libraries/shared/invitations/${received.id}/decline`]: () => invitations.change(empty()),
    })

    await user.click(await within(section()).findByRole('button', { name: m.shared_decline() }))

    expect(await screen.findByText(m.shared_declined())).toBeTruthy()
    expect(await within(section()).findByText(m.shared_none_title())).toBeTruthy()
    expect(sent(calls, 'POST', `/api/libraries/shared/invitations/${received.id}/decline`)).toHaveLength(1)
  })

  it('says when the invitation is gone and drops it', async () => {
    const invitations = changing([received], [])
    const { user } = await openAccount({
      'GET /api/libraries': () => json(200, [personal]),
      'GET /api/libraries/shared/invitations': invitations.get,
      [`POST /api/libraries/shared/invitations/${received.id}/accept`]: () =>
        invitations.change(apiError(404, 'library_invitation_not_found')),
    })

    await user.click(await within(section()).findByRole('button', { name: m.shared_accept() }))

    expect(await screen.findByText(m.error_library_invitation_not_found())).toBeTruthy()
    expect(await within(section()).findByText(m.shared_none_title())).toBeTruthy()
  })
})

describe('the invitation notice', () => {
  const {
    'GET /api/albums': albums,
    'GET /api/me/navigation': navigation,
    'GET /api/me/notices?offset=0&limit=20': notices,
    'GET /api/guest-files?limit=1': guests,
  } = shellApi()
  const shell = {
    'GET /api/albums': albums,
    'GET /api/me/navigation': navigation,
    'GET /api/me/notices?offset=0&limit=20': notices,
    'GET /api/guest-files?limit=1': guests,
  }

  it('shows on every page and leads to the account', async () => {
    mockApi({
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal]),
      'GET /api/libraries/shared/invitations': () => json(200, [received]),
      ...accountPage,
      ...shell,
    })
    const { router, user } = renderApp('/albums')

    const notice = (await screen.findByText(m.shared_notice_title())).closest<HTMLElement>('[role=status]')
    if (!notice) throw new Error('no notice')
    expect(within(notice).getByText(m.shared_invited_you({ name: ben.name }))).toBeTruthy()
    await user.click(within(notice).getByRole('button', { name: m.shared_notice_show() }))

    expect(router.state.location.pathname).toBe('/account')
    expect(await within(section()).findByRole('button', { name: m.shared_accept() })).toBeTruthy()
    expect(screen.queryByText(m.shared_notice_title())).toBeNull()
  })

  it('stays away from members without asking for invitations', async () => {
    const calls = mockApi({
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal, shared]),
      ...shellApi(),
    })
    renderApp('/albums')
    await screen.findByText(m.albums_empty_title())

    expect(screen.queryByText(m.shared_notice_title())).toBeNull()
    expect(calls.map((call) => call.path)).not.toContain('/api/libraries/shared/invitations')
  })

  it('stays away when there is no invitation', async () => {
    mockApi({
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal]),
      'GET /api/libraries/shared/invitations': () => json(200, [invitation(carla, ben)]),
      ...shell,
    })
    renderApp('/albums')
    await screen.findByText(m.albums_empty_title())

    await waitFor(() => expect(screen.queryByText(m.shared_notice_title())).toBeNull())
  })
})

describe('running the shared library', () => {
  it('lists the members and who is invited', async () => {
    await openAccount({ 'GET /api/libraries/shared/invitations': () => json(200, [invitation(carla, ben)]) })

    const members = await within(section()).findByRole('list', { name: m.shared_members() })
    const items = within(members).getAllByRole('listitem')
    expect(items.map((item) => item.textContent)).toEqual([
      `${me.name}${m.shared_you()}`,
      ben.name,
      `${carla.name}${m.shared_invited()}${m.shared_invited_by({ name: ben.name, date: formatDate('2026-12-20T10:00:00Z') })}`,
    ])
    expect(within(section()).getByText(m.shared_member_count({ count: 2, shown: '2' }))).toBeTruthy()
  })

  it('invites only users who are neither members nor invited', async () => {
    const invitations = changing([invitation(dora, ben)], [invitation(dora, ben), invitation(carla, self)])
    const { calls, user } = await openAccount({
      'GET /api/libraries/shared/invitations': invitations.get,
      'POST /api/libraries/shared/invitations': () => invitations.change(json(201, invitation(carla, self))),
    })

    await user.click(await within(section()).findByRole('combobox', { name: m.shared_invite_label() }))
    const options = await screen.findAllByRole('option')
    expect(options.map((option) => option.textContent)).toEqual([carla.name])
    await user.click(options[0] ?? document.body)
    await user.click(within(section()).getByRole('button', { name: m.shared_invite() }))

    expect(await screen.findByText(m.shared_invite_sent({ name: carla.name }))).toBeTruthy()
    expect(sent(calls, 'POST', '/api/libraries/shared/invitations')).toEqual([{ userId: carla.id }])
    expect(await within(section()).findByText(m.shared_invite_nobody())).toBeTruthy()
  })

  it('asks whom to invite before sending', async () => {
    const { calls, user } = await openAccount()

    await user.click(await within(section()).findByRole('button', { name: m.shared_invite() }))

    expect(within(section()).getByText(m.shared_invite_missing())).toBeTruthy()
    expect(sent(calls, 'POST', '/api/libraries/shared/invitations')).toEqual([])
  })

  it('says why an invitation was refused and keeps the choice', async () => {
    const { user } = await openAccount({
      'POST /api/libraries/shared/invitations': () => apiError(409, 'already_invited'),
    })

    await user.click(await within(section()).findByRole('combobox', { name: m.shared_invite_label() }))
    await user.click(await screen.findByRole('option', { name: carla.name }))
    await user.click(within(section()).getByRole('button', { name: m.shared_invite() }))

    expect(await screen.findByText(m.error_already_invited())).toBeTruthy()
    expect(within(section()).getByRole<HTMLInputElement>('combobox', { name: m.shared_invite_label() }).value).toBe(
      carla.name,
    )
  })

  it('says when there is nobody left to invite', async () => {
    await openAccount({ 'GET /api/users': () => json(200, [self, ben]) })

    expect(await within(section()).findByText(m.shared_invite_nobody())).toBeTruthy()
  })

  it('renames it', async () => {
    const renamed = { ...shared, name: 'Berg family' }
    const libraries = changing([personal, shared], [personal, renamed])
    const { calls, user } = await openAccount({
      'GET /api/libraries': libraries.get,
      'PATCH /api/libraries/shared': () => libraries.change(json(200, renamed)),
    })

    await user.click(await within(section()).findByRole('button', { name: m.shared_rename() }))
    const name = within(await dialog()).getByLabelText<HTMLInputElement>(m.name())
    expect(name.value).toBe('Family')
    await user.clear(name)
    await user.type(name, 'Berg family{Enter}')

    expect(await within(section()).findByRole('heading', { level: 3, name: 'Berg family' })).toBeTruthy()
    expect(sent(calls, 'PATCH', '/api/libraries/shared')).toEqual([{ name: 'Berg family' }])
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('leaves it with a copy of only what the user added', async () => {
    const libraries = changing([personal, shared], [personal])
    const { calls, user } = await openAccount({
      'GET /api/libraries': libraries.get,
      'POST /api/libraries/shared/leave': () => libraries.change(empty()),
    })

    await user.click(await within(section()).findByRole('button', { name: m.shared_leave() }))
    const leaving = await dialog()
    expect(within(leaving).getByText(m.shared_leave_description())).toBeTruthy()
    expect(
      within(leaving)
        .getByRole<HTMLInputElement>('radio', { name: m.shared_keep_everything() })
        .getAttribute('aria-checked'),
    ).toBe('true')
    await user.click(within(leaving).getByRole('radio', { name: m.shared_keep_mine() }))
    await user.click(within(leaving).getByRole('button', { name: m.shared_leave() }))

    expect(await screen.findByText(m.shared_left())).toBeTruthy()
    expect(sent(calls, 'POST', '/api/libraries/shared/leave')).toEqual([{ keep: 'mine' }])
    expect(await within(section()).findByText(m.shared_none_title())).toBeTruthy()
  })

  it('dissolves it when the last member leaves, taking everything along', async () => {
    const libraries = changing([personal, alone], [personal])
    const { calls, user } = await openAccount({
      'GET /api/libraries': libraries.get,
      'POST /api/libraries/shared/leave': () => libraries.change(empty()),
    })

    await user.click(await within(section()).findByRole('button', { name: m.shared_dissolve() }))
    const leaving = await dialog()
    expect(within(leaving).getByText(m.shared_leave_last())).toBeTruthy()
    expect(within(leaving).queryByRole('radio')).toBeNull()
    await user.click(within(leaving).getByRole('button', { name: m.shared_dissolve() }))

    expect(await screen.findByText(m.shared_dissolved())).toBeTruthy()
    expect(sent(calls, 'POST', '/api/libraries/shared/leave')).toEqual([{ keep: 'everything' }])
  })

  it('stays in it when leaving fails', async () => {
    const { user } = await openAccount({ 'POST /api/libraries/shared/leave': () => apiError(403, 'not_a_member') })

    await user.click(await within(section()).findByRole('button', { name: m.shared_leave() }))
    await user.click(within(await dialog()).getByRole('button', { name: m.shared_leave() }))

    expect(await screen.findByText(m.error_not_a_member())).toBeTruthy()
    expect(screen.getByRole('dialog')).toBeTruthy()
  })
})

describe('rules for sharing automatically', () => {
  /** Adds one by the plus, which comes before the button of an empty list. */
  const addRule = async (user: User) => {
    const [plus] = within(rulesSection()).getAllByRole('button', { name: m.rules_add() })
    await user.click(plus ?? document.body)
  }
  const rulesSection = () => screen.getByRole('region', { name: m.rules_title() })
  const rule = (number: number) =>
    within(rulesSection()).getByRole('listitem', { name: m.rules_rule({ number: String(number) }) })
  const since = (number: number) =>
    within(rule(number)).getByRole('combobox', { name: m.rules_since() }).querySelector('[data-slot=select-value]')
      ?.textContent
  const day = (number: number) => within(rule(number)).getByRole('button', { name: m.rules_start_date() })
  const save = () => within(rulesSection()).getByRole<HTMLButtonElement>('button', { name: m.ui_save() })
  const saving = (calls: ReturnType<typeof mockApi>) => sent(calls, 'PUT', '/api/me/contribution-rules')
  const answer = (call: { body: unknown }) => json(200, call.body)

  async function openRules(rules: ContributionRule[], handlers: Handlers = {}) {
    const opened = await openAccount({
      'GET /api/me/contribution-rules': () => json(200, { rules }),
      'PUT /api/me/contribution-rules': answer,
      ...handlers,
    })
    await screen.findByRole('region', { name: m.rules_title() })
    await waitFor(() => within(rulesSection()).getAllByRole('button', { name: m.rules_add() }))
    return opened
  }

  async function choose(user: User, number: number, label: string) {
    await user.click(within(rule(number)).getByRole('combobox', { name: m.rules_since() }))
    await user.click(await screen.findByRole('option', { name: label }))
  }

  it('is only offered to members', async () => {
    const { calls } = await openAccount({ 'GET /api/libraries': () => json(200, [personal]) })
    await within(section()).findByText(m.shared_none_title())

    expect(screen.queryByRole('region', { name: m.rules_title() })).toBeNull()
    expect(calls.map((call) => call.path)).not.toContain('/api/me/contribution-rules')
  })

  it('shows the saved rules', async () => {
    await openRules([
      { cameraOnly: true, startDate: '2024-05-01' },
      { cameraOnly: false, startDate: null },
    ])

    expect(since(1)).toBe(m.rules_since_date())
    expect(day(1).textContent).toBe(formatDay('2024-05-01'))
    expect(within(rule(1)).getByRole('switch', { name: m.rules_camera_only() }).getAttribute('aria-checked')).toBe(
      'true',
    )
    expect(since(2)).toBe(m.rules_since_always())
    expect(within(rule(2)).getByRole('switch', { name: m.rules_camera_only() }).getAttribute('aria-checked')).toBe(
      'false',
    )
    expect(save().disabled).toBe(true)
    expect(within(rulesSection()).queryByRole('button', { name: m.rules_discard() })).toBeNull()
  })

  it('saves a new rule and says so', async () => {
    const { calls, user } = await openRules([])
    expect(within(rulesSection()).getByText(m.rules_none())).toBeTruthy()
    expect(within(rulesSection()).queryByRole('button', { name: m.ui_save() })).toBeNull()

    const [, first] = within(rulesSection()).getAllByRole('button', { name: m.rules_add() })
    expect(first?.textContent).toBe(m.rules_add())
    await user.click(first ?? document.body)
    await user.click(within(rule(1)).getByRole('switch', { name: m.rules_camera_only() }))
    await user.click(save())

    expect(await screen.findByText(m.rules_saved())).toBeTruthy()
    expect(saving(calls)).toEqual([{ rules: [{ cameraOnly: true, startDate: null }] }])
    await waitFor(() => expect(save().disabled).toBe(true))
  })

  it('asks for a day before saving a rule that needs one', async () => {
    const { calls, user } = await openRules([{ cameraOnly: false, startDate: null }])

    await choose(user, 1, m.rules_since_date())
    expect(within(rule(1)).queryByText(m.rules_date_missing())).toBeNull()
    await user.click(save())

    expect(within(rule(1)).getByText(m.rules_date_missing())).toBeTruthy()
    expect(day(1).getAttribute('aria-invalid')).toBe('true')
    expect(saving(calls)).toEqual([])
  })

  it('takes the day from the calendar', async () => {
    const { calls, user } = await openRules([{ cameraOnly: false, startDate: '2024-05-01' }])

    await user.click(day(1))
    await user.click(await screen.findByRole('button', { name: /May 15/ }))
    expect(day(1).textContent).toBe(formatDay('2024-05-15'))
    await user.click(save())

    await waitFor(() => expect(saving(calls)).toEqual([{ rules: [{ cameraOnly: false, startDate: '2024-05-15' }] }]))
  })

  it('keeps the day when switching to everything and back', async () => {
    const { calls, user } = await openRules([{ cameraOnly: false, startDate: '2024-05-01' }])

    await choose(user, 1, m.rules_since_always())
    await user.click(save())
    await waitFor(() => expect(saving(calls)).toEqual([{ rules: [{ cameraOnly: false, startDate: null }] }]))
    await choose(user, 1, m.rules_since_date())

    expect(within(rule(1)).getByText(m.rules_pick_date())).toBeTruthy()
  })

  it('asks to save once the last rule was taken out, not for a new one', async () => {
    const { calls, user } = await openRules([{ cameraOnly: true, startDate: null }])
    await user.click(within(rule(1)).getByRole('button', { name: m.rules_remove({ number: '1' }) }))
    expect(within(rulesSection()).getByText(m.rules_none())).toBeTruthy()
    expect(within(rulesSection()).getByRole('button', { name: m.rules_add() }).textContent).toBe('')
    await user.click(save())
    expect(await screen.findByText(m.rules_saved())).toBeTruthy()
    expect(saving(calls)).toEqual([{ rules: [] }])
  })

  it('removes a rule and discards changes on request', async () => {
    const { calls, user } = await openRules([
      { cameraOnly: true, startDate: null },
      { cameraOnly: false, startDate: null },
    ])

    await user.click(within(rule(1)).getByRole('button', { name: m.rules_remove({ number: '1' }) }))
    expect(within(rulesSection()).getAllByRole('listitem')).toHaveLength(1)
    await user.click(within(rulesSection()).getByRole('button', { name: m.rules_discard() }))

    expect(within(rulesSection()).getAllByRole('listitem')).toHaveLength(2)
    expect(within(rule(1)).getByRole('switch', { name: m.rules_camera_only() }).getAttribute('aria-checked')).toBe(
      'true',
    )
    expect(save().disabled).toBe(true)
    expect(saving(calls)).toEqual([])
  })

  it(`stops adding at ${MAX_RULES} rules`, async () => {
    const { user } = await openRules(
      Array.from({ length: MAX_RULES - 1 }, () => ({ cameraOnly: false, startDate: null })),
    )
    const add = within(rulesSection()).getByRole<HTMLButtonElement>('button', { name: m.rules_add() })
    expect(add.disabled).toBe(false)

    await user.click(add)

    expect(add.disabled).toBe(true)
    expect(within(rulesSection()).getByText(m.rules_limit({ max: String(MAX_RULES) }))).toBeTruthy()
  })

  it('keeps the edits when saving fails', async () => {
    const { user } = await openRules([], {
      'PUT /api/me/contribution-rules': () => apiError(400, 'invalid_contribution_rules'),
    })

    await addRule(user)
    await user.click(save())

    expect(await screen.findByText(m.error_invalid_contribution_rules())).toBeTruthy()
    expect(rule(1)).toBeTruthy()
    expect(save().disabled).toBe(false)
  })
})
