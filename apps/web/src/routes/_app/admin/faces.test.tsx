import { cleanup, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { FaceRecognition } from '@/lib/api/schema.gen'
import { formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

const accepted = '2026-05-04T10:00:00Z'
const running: FaceRecognition = {
  enabled: true,
  licenceAcceptedAt: accepted,
  model: { state: 'ready' },
  scanned: 300,
  total: 1200,
  waiting: 4,
  faces: 1530,
  people: 17,
  runtimeError: null,
}
const off: FaceRecognition = {
  ...running,
  enabled: false,
  licenceAcceptedAt: null,
  model: { state: 'missing' },
  scanned: 0,
  waiting: 0,
  faces: 0,
  people: 0,
}

function openFaces(status: FaceRecognition, handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, { ...me, isAdmin: true }),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/faces': () => json(200, status),
    ...handlers,
  })
  return { calls, ...renderApp('/admin/faces') }
}

const enabled = () => screen.findByRole('switch', { name: m.faces_enabled() })
const sent = (calls: { method: string; path: string; body?: unknown }[], method: string) =>
  calls.filter((call) => call.method === method).map((call) => call.body)

describe('face recognition', () => {
  it('turns on only once the licence, stated with a link, is accepted', async () => {
    const { calls, user } = openFaces(off, {
      'PATCH /api/admin/faces': () =>
        json(200, {
          ...off,
          enabled: true,
          licenceAcceptedAt: accepted,
          model: { state: 'downloading', done: 0, total: 1 },
        }),
    })

    await user.click(await enabled())
    const dialog = await screen.findByRole('dialog', { name: m.faces_accept_title() })
    expect(within(dialog).getByText(m.faces_licence())).toBeTruthy()
    expect(within(dialog).getByRole('link', { name: m.faces_licence_link() }).getAttribute('href')).toBe(
      'https://github.com/deepinsight/insightface#license',
    )
    await user.click(within(dialog).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(sent(calls, 'PATCH')).toEqual([])
    expect((await enabled()).getAttribute('aria-checked')).toBe('false')

    await user.click(await enabled())
    await user.click(await screen.findByRole('button', { name: m.faces_accept() }))

    await waitFor(async () => expect((await enabled()).getAttribute('aria-checked')).toBe('true'))
    expect(sent(calls, 'PATCH')).toEqual([{ enabled: true, acceptLicence: true }])
    expect(await screen.findByText(m.faces_licence_accepted({ date: formatDateTime(accepted) }))).toBeTruthy()
  })

  it('notices when the server got the models on another try', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    let model: FaceRecognition['model'] = { state: 'failed', reason: 'the connection broke off' }
    openFaces(running, { 'GET /api/admin/faces': () => json(200, { ...running, model }) })

    expect(await screen.findByText('the connection broke off')).toBeTruthy()
    model = { state: 'ready' }
    await vi.advanceTimersByTimeAsync(5_000)

    expect(await screen.findByText(m.model_ready())).toBeTruthy()
    expect(screen.queryByText(m.model_failed())).toBeNull()
  })

  it('stays off and says why when it cannot be turned on', async () => {
    const { user } = openFaces(off, { 'PATCH /api/admin/faces': () => apiError(403, 'forbidden') })

    await user.click(await enabled())
    await user.click(await screen.findByRole('button', { name: m.faces_accept() }))

    expect(await screen.findByText(m.error_forbidden())).toBeTruthy()
    expect(screen.getByRole('dialog', { name: m.faces_accept_title() })).toBeTruthy()
  })

  it('shows how far it has come and what was found, and turns off without a question', async () => {
    const { calls, user } = openFaces(running, {
      'PATCH /api/admin/faces': () => json(200, { ...running, enabled: false }),
    })

    const shown = m.faces_scanned({ scanned: '300', total: '1,200' })
    expect((await screen.findByRole('progressbar', { name: shown })).getAttribute('aria-valuenow')).toBe('25')
    expect(screen.getByText(m.faces_found({ faces: '1,530', people: '17' }))).toBeTruthy()

    await user.click(await enabled())
    await waitFor(async () => expect((await enabled()).getAttribute('aria-checked')).toBe('false'))
    expect(sent(calls, 'PATCH')).toEqual([{ enabled: false }])
  })

  it('deletes what was found after saying what is lost', async () => {
    const { calls, user } = openFaces(running, { 'DELETE /api/admin/faces': () => json(200, off) })

    await user.click(await screen.findByRole('button', { name: m.faces_delete_open() }))
    const dialog = await screen.findByRole('alertdialog', { name: m.faces_delete_title() })
    expect(within(dialog).getByText(m.faces_delete_confirm({ faces: '1,530' }))).toBeTruthy()
    expect(sent(calls, 'DELETE')).toEqual([])
    await user.click(within(dialog).getByRole('button', { name: m.faces_delete_submit() }))

    expect(await screen.findByText(m.faces_deleted())).toBeTruthy()
    expect(sent(calls, 'DELETE')).toHaveLength(1)
    await waitFor(() => expect(screen.queryByRole('button', { name: m.faces_delete_open() })).toBeNull())
  })

  it('fetches models that are missing, and offers nothing to fetch or delete while it is off and new', async () => {
    const { calls, user } = openFaces(
      { ...running, model: { state: 'failed', reason: 'no space left' } },
      { 'POST /api/admin/faces/download': () => json(202, running) },
    )
    expect(await screen.findByText('no space left')).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.model_download() }))
    expect(await screen.findByText(m.model_ready())).toBeTruthy()
    expect(sent(calls, 'POST')).toHaveLength(1)
    cleanup()

    openFaces(off)
    expect(await screen.findByText(m.model_missing())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.model_download() })).toBeNull()
    expect(screen.queryByRole('button', { name: m.faces_delete_open() })).toBeNull()
  })
})
