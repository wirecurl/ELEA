import { cleanup, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Restore, Snapshot } from '@/lib/api/schema.gen'
import { formatExactTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { renderApp } from '@/test/app'
import { idle } from '@/test/restore'

afterEach(() => {
  vi.unstubAllGlobals()
})

const INVITATION = '/api/invitations/k3v9-token'
const BACKUP = `${INVITATION}/backup`
const snapshot = (createdAt: string, contents: Snapshot['contents']): Snapshot => ({
  name: `elea-${createdAt.replaceAll(/[-:]/g, '')}.sqlite`,
  createdAt,
  size: 48_000_000,
  beforeRestore: false,
  beforeUpdate: false,
  contents,
})
const holds = { photos: 1234, albums: 12, users: 3 }
const newer = snapshot('2026-12-21T02:00:00Z', holds)
const older = snapshot('2026-12-20T02:00:00Z', holds)

type Handlers = Parameters<typeof mockApi>[0]

function openInvitation(handlers: Handlers, invitation: unknown = { admin: true, first: true }) {
  const calls = mockApi({
    [`GET ${INVITATION}`]: () => json(200, invitation),
    'GET /api/auth/oidc/providers': () => json(200, []),
    ...handlers,
  })
  return { calls, ...renderApp('/invite/k3v9-token') }
}

const haveBackup = () => screen.findByRole('button', { name: m.backup_have() })
const restoreButton = () => screen.findByRole('button', { name: m.backup_restore() })

describe('restoring a backup into a fresh server', () => {
  it('is offered only to the first admin', async () => {
    for (const invitation of [
      { admin: true, first: false },
      { admin: false, first: true },
    ]) {
      openInvitation({}, invitation)
      await screen.findByRole('button', { name: m.invite_submit() })
      expect(screen.queryByRole('button', { name: m.backup_have() })).toBeNull()
      cleanup()
    }
  })

  it('finds the snapshots, takes the newest unless told otherwise, and leads to the sign-in', async () => {
    let snapshots: Snapshot[] = []
    let started = false
    const states: Restore[] = [
      { ...idle, state: 'checking', snapshot: older.name, checked: 1, toCheck: 2 },
      { ...idle, state: 'done', snapshot: older.name },
    ]
    const { calls, user } = openInvitation({
      [`GET ${BACKUP}`]: () =>
        json(200, { snapshots, restore: started ? (states.length > 1 ? states.shift() : states[0]) : idle }),
      [`POST ${BACKUP}`]: () => {
        started = true
        return json(202, states[0])
      },
    })
    await user.click(await haveBackup())
    expect(await screen.findByText(m.backup_none())).toBeTruthy()
    expect((await restoreButton()).hasAttribute('disabled')).toBe(true)

    snapshots = [{ ...newer, beforeUpdate: true }, older]
    await user.click(screen.getByRole('button', { name: m.backup_look_again() }))
    const newest = await screen.findByRole('radio', { name: formatExactTime(newer.createdAt) })
    expect(newest.getAttribute('aria-checked')).toBe('true')
    expect(screen.getAllByText(m.snapshot_before_update(), { exact: false })).toHaveLength(1)
    await user.click(screen.getByRole('radio', { name: formatExactTime(older.createdAt) }))
    await user.click(await restoreButton())

    expect(await screen.findByRole('progressbar')).toBeTruthy()
    expect(calls.find(({ method }) => method === 'POST')?.body).toEqual({
      snapshot: older.name,
      withoutMissing: false,
    })
    expect(await screen.findByText(m.backup_done_title())).toBeTruthy()
    expect(screen.getByRole('link', { name: m.invite_sign_in() }).getAttribute('href')).toBe('/sign-in')
  })

  it('stops at missing files and goes on without them only when told to', async () => {
    const failed: Restore = {
      ...idle,
      state: 'failed',
      snapshot: newer.name,
      error: 'originals_incomplete',
      missing: 7,
    }
    let restore = failed
    const { calls, user } = openInvitation({
      [`GET ${BACKUP}`]: () => json(200, { snapshots: [newer], restore }),
      [`POST ${BACKUP}`]: () => {
        restore = { ...idle, state: 'done', snapshot: newer.name, missing: 7, secretsSealed: true }
        return json(202, restore)
      },
    })
    await user.click(await haveBackup())
    expect(await screen.findByText(m.backup_incomplete({ count: 7, shown: '7' }))).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.backup_restore_anyway() }))

    expect(await screen.findByText(m.backup_done_missing({ count: 7, shown: '7' }))).toBeTruthy()
    expect(screen.getByText(m.backup_done_sealed())).toBeTruthy()
    expect(calls.find(({ method }) => method === 'POST')?.body).toEqual({ snapshot: newer.name, withoutMissing: true })
  })

  it('shows one that runs already to whoever opens the link again', async () => {
    openInvitation({
      [`GET ${BACKUP}`]: () =>
        json(200, { snapshots: [], restore: { ...idle, state: 'switching', snapshot: newer.name } }),
    })

    expect(await screen.findByText(m.backup_restoring())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.backup_start_empty() })).toBeNull()
  })

  it('says how it went to whoever opens the link after the restored server forgot it', async () => {
    openInvitation({
      [`GET ${INVITATION}`]: () => apiError(404, 'invitation_not_found'),
      [`GET ${BACKUP}`]: () => json(200, { snapshots: [], restore: { ...idle, state: 'done', snapshot: newer.name } }),
    })
    expect(await screen.findByText(m.backup_done_title())).toBeTruthy()

    cleanup()
    openInvitation({
      [`GET ${INVITATION}`]: () => apiError(404, 'invitation_not_found'),
      [`GET ${BACKUP}`]: () => apiError(404, 'invitation_not_found'),
    })
    expect(await screen.findByText(m.invite_invalid_title())).toBeTruthy()
  })

  it('says when the snapshots found cannot be read, and leads back to an empty start', async () => {
    const { user } = openInvitation({
      [`GET ${BACKUP}`]: () => json(200, { snapshots: [snapshot('2026-12-21T02:00:00Z', null)], restore: idle }),
    })
    await user.click(await haveBackup())
    expect(await screen.findByText(m.backup_none_readable())).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.backup_start_empty() }))

    expect(await screen.findByRole('button', { name: m.invite_submit() })).toBeTruthy()
  })

  it('says why the server refused', async () => {
    const { user } = openInvitation({
      [`GET ${BACKUP}`]: () => json(200, { snapshots: [newer], restore: idle }),
      [`POST ${BACKUP}`]: () => apiError(409, 'server_in_use'),
    })
    await user.click(await haveBackup())
    await user.click(await restoreButton())

    const alert = await screen.findByRole('alert')
    expect(within(alert).getByText(m.error_server_in_use())).toBeTruthy()
    await waitFor(async () => expect((await restoreButton()).hasAttribute('disabled')).toBe(false))
  })
})
