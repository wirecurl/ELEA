import { act, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { NoticePage, TrashNotice } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { type ApiCall, applied, commandsIn, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { ben, entry, personal, shared, summary } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const NOTICES = 'GET /api/me/notices?offset=0&limit=20'
const cleo = { id: '01890a5d-ac96-774b-bcce-b302099a8061', name: 'Cleo' }

const preview = (id: string) => summary(entry(id, '2024-05', 1, { libraryId: shared.id }))

function notice(id: string, extra: Partial<TrashNotice> = {}): TrashNotice {
  return {
    id,
    trashedBy: [ben],
    updatedAt: '2026-12-20T10:00:00Z',
    seenAt: null,
    count: 3,
    deleted: 0,
    assetIds: ['a1', 'a2', 'a3'],
    previews: [preview('a1'), preview('a2'), preview('a3')],
    ...extra,
  }
}

const page = (notices: TrashNotice[], unseen: number): NoticePage => ({ notices, unseen, alerts: [], hasMore: false })

/** The app at an empty trash, with the user in the shared library unless `libraries` says otherwise. */
function noticesApi(
  notices: (call: ApiCall) => Response,
  overrides: Record<string, Parameters<typeof mockApi>[0][string]> = {},
) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/trash?offset=0&limit=200': () => json(200, { assets: [], hasMore: false }),
    [NOTICES]: notices,
    'POST /api/me/notices/seen': () => empty(),
    'POST /api/commands': applied,
    ...overrides,
  })
}

const bell = () => screen.findByRole('button', { name: /^Notifications/ })

async function openMenu(user: ReturnType<typeof renderApp>['user']) {
  await user.click(await bell())
  return screen.findByRole('dialog')
}

describe('notices', () => {
  it('shows no bell outside the shared library and asks for nothing', async () => {
    const calls = noticesApi(() => json(200, page([], 0)), {
      'GET /api/libraries': () => json(200, [personal]),
    })
    renderApp('/trash')

    expect(await screen.findByText(m.trash_empty_title())).toBeTruthy()
    expect(screen.queryByRole('button', { name: /^Notifications/ })).toBeNull()
    expect(calls.some((call) => call.path.startsWith('/api/me/notices'))).toBe(false)
  })

  it('counts the notices not seen on the bell and lists who put how many photos in the trash', async () => {
    const assetIds = ['a1', 'a2', 'a3', 'a4', 'a5']
    noticesApi(() => json(200, page([notice('n1', { trashedBy: [cleo, ben], assetIds, count: 5 })], 1)))
    const { user } = renderApp('/trash')

    await waitFor(async () =>
      expect((await bell()).getAttribute('aria-label')).toBe(m.notices_label_unseen({ shown: '1' })),
    )
    const menu = await openMenu(user)

    const title = m.notices_trashed({ names: 'Cleo and Ben', people: 2, count: 5, shown: '5' })
    expect(within(menu).getByText(title)).toBeTruthy()
    expect(within(menu).getByText(m.notices_new())).toBeTruthy()
    expect(within(menu).getAllByRole('img', { name: m.tile_photo() })).toHaveLength(3)
    expect(within(menu).getByLabelText(m.notices_more_previews({ count: 2, shown: '2' }))).toBeTruthy()
    await waitFor(() => expect(document.activeElement).toBe(menu))
  })

  it('agrees the German verb with how many put photos in the trash', () => {
    const de = { locale: 'de' } as const
    expect(m.notices_trashed({ names: 'Ben', people: 1, count: 1, shown: '1' }, de)).toBe(
      'Ben hat eines deiner Fotos in den Papierkorb gelegt',
    )
    expect(m.notices_trashed({ names: 'Ben und Cleo', people: 2, count: 14, shown: '14' }, de)).toBe(
      'Ben und Cleo haben 14 deiner Fotos in den Papierkorb gelegt',
    )
  })

  it('marks a notice as seen', async () => {
    let seen = false
    const calls = noticesApi(() =>
      json(
        200,
        page(
          [
            notice('n1', { seenAt: seen ? '2026-12-21T10:00:00Z' : null }),
            notice('n0', { seenAt: '2026-12-19T10:00:00Z' }),
          ],
          seen ? 0 : 1,
        ),
      ),
    )
    const { user } = renderApp('/trash')
    const menu = await openMenu(user)

    const buttons = within(menu).getAllByRole('button', { name: m.notices_mark_seen() })
    expect(buttons).toHaveLength(1)
    seen = true
    await user.click(buttons[0] ?? menu)

    const marked = calls.filter((call) => call.path === '/api/me/notices/seen').map((call) => call.body)
    expect(marked).toEqual([{ noticeIds: ['n1'] }])
    await waitFor(() => expect(within(menu).queryByText(m.notices_new())).toBeNull())
    expect(within(menu).queryByRole('button', { name: m.notices_mark_seen() })).toBeNull()
    expect((await bell()).getAttribute('aria-label')).toBe(m.notices_title())
  })

  it('says how many were deleted for good and offers nothing more once none is in the trash', async () => {
    const seenAt = '2026-12-21T10:00:00Z'
    noticesApi(() =>
      json(
        200,
        page(
          [
            notice('some', { assetIds: ['a1', 'a2'], previews: [preview('a1'), preview('a2')], deleted: 1, seenAt }),
            notice('all', { count: 2, deleted: 2, assetIds: [], previews: [], seenAt }),
          ],
          0,
        ),
      ),
    )
    const { user } = renderApp('/trash')
    const menu = await openMenu(user)

    const [some, all] = within(menu)
      .getAllByRole('listitem')
      .filter((item) => item.dataset.slot === 'item')
    if (!some || !all) throw new Error('two notices')
    const outcome = [m.notices_in_trash({ shown: '2' }), m.notices_deleted({ shown: '1' })].join(' · ')
    expect(within(some).getByText((text) => text.endsWith(outcome))).toBeTruthy()
    expect(within(all).getByText((text) => text.endsWith(` · ${m.notices_deleted({ shown: '2' })}`))).toBeTruthy()
    expect(within(all).queryByRole('button')).toBeNull()
    expect(within(all).queryByRole('img')).toBeNull()
  })

  it('restores what is still in the trash right from the notice', async () => {
    const calls = noticesApi(() => json(200, page([notice('n1')], 1)))
    const { user } = renderApp('/trash')
    const menu = await openMenu(user)

    await user.click(within(menu).getByRole('button', { name: m.trash_restore() }))

    expect(await screen.findByText(m.trash_restored({ count: 3, shown: '3' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'restore', assetIds: ['a1', 'a2', 'a3'] }])
    await waitFor(() => expect(calls.filter((call) => `${call.method} ${call.path}` === NOTICES)).toHaveLength(2))
  })

  it('leads to the part of the trash the notice is about and back to all of it', async () => {
    const calls = noticesApi(() => json(200, page([notice('n1')], 1)), {
      'GET /api/trash?offset=0&limit=200&notice=n1': () => json(200, { assets: [], hasMore: false }),
    })
    const { router, user } = renderApp('/trash')
    const menu = await openMenu(user)

    await user.click(within(menu).getByRole('button', { name: m.notices_show_in_trash() }))

    expect(await screen.findByText(m.trash_notice_filter())).toBeTruthy()
    expect(screen.getByText(m.trash_notice_empty_title())).toBeTruthy()
    expect(router.state.location.search).toEqual({ notice: 'n1' })
    expect(screen.queryByRole('dialog')).toBeNull()
    expect(calls.some((call) => call.path === '/api/trash?offset=0&limit=200&notice=n1')).toBe(true)

    await user.click(screen.getByRole('button', { name: m.trash_notice_show_all() }))
    expect(await screen.findByText(m.trash_empty_title())).toBeTruthy()
    expect(screen.queryByText(m.trash_notice_filter())).toBeNull()
  })

  it('shows a new notice without a reload when the server announces a change', async () => {
    let notices: TrashNotice[] = []
    noticesApi(() => json(200, page(notices, notices.length)))
    renderApp('/trash')
    expect((await bell()).getAttribute('aria-label')).toBe(m.notices_title())

    notices = [notice('n1')]
    act(() => {
      FakeEventSource.opened.at(-1)?.change(7)
      FakeEventSource.opened.at(-1)?.change(8)
    })

    await waitFor(async () =>
      expect((await bell()).getAttribute('aria-label')).toBe(m.notices_label_unseen({ shown: '1' })),
    )
  })

  it('says when there is nothing to tell', async () => {
    noticesApi(() => json(200, page([], 0)))
    const { user } = renderApp('/trash')
    const menu = await openMenu(user)

    expect(within(menu).getByText(m.notices_empty())).toBeTruthy()
  })
})
