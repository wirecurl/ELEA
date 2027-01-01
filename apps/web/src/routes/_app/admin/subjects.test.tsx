import { screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { SubjectSelection } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

const off: SubjectSelection = {
  enabled: false,
  model: { state: 'missing' },
  sky: { state: 'missing' },
  skySize: 271_924_875,
  runtimeError: null,
}
const ready: SubjectSelection = {
  enabled: true,
  model: { state: 'ready' },
  sky: { state: 'ready' },
  skySize: 271_924_875,
  runtimeError: null,
}

function openSubjects(status: () => SubjectSelection, handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, { ...me, isAdmin: true }),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/subjects': () => json(200, status()),
    ...handlers,
  })
  return { calls, ...renderApp('/admin/subjects') }
}

const enabled = () => screen.findByRole('switch', { name: m.subjects_enabled() })

describe('the selection of subjects', () => {
  it('says where the model comes from and how large it is before it is turned on', async () => {
    openSubjects(() => off)
    expect((await enabled()).getAttribute('aria-checked')).toBe('false')
    expect(screen.getByText(m.subjects_licence())).toBeTruthy()
    expect(screen.getByRole('link', { name: m.subjects_licence_link() }).getAttribute('href')).toBe(
      'https://github.com/ZhengPeng7/BiRefNet',
    )
    expect(screen.getByText(m.subjects_model_size())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.model_download() })).toBeNull()
  })

  it('turns on without another question, and follows the download until the model is there', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    let status = off
    const { calls, user } = openSubjects(() => status, {
      'PATCH /api/admin/subjects': () => {
        status = { ...off, enabled: true, model: { state: 'downloading', done: 56_000_000, total: 224_000_000 } }
        return json(200, status)
      },
    })
    await user.click(await enabled())
    expect((await screen.findByRole('progressbar')).getAttribute('aria-valuenow')).toBe('25')
    expect(calls.filter(({ method }) => method === 'PATCH').map(({ body }) => body)).toEqual([{ enabled: true }])
    expect(await screen.findByText(m.settings_saved())).toBeTruthy()

    status = ready
    await vi.advanceTimersByTimeAsync(1_000)
    expect(await screen.findByText(m.model_ready())).toBeTruthy()
    expect(screen.queryByText(m.model_import())).toBeNull()
  })

  it('stays as it was when turning it off fails', async () => {
    const { user } = openSubjects(() => ready, {
      'PATCH /api/admin/subjects': () => apiError(403, 'forbidden'),
    })
    await user.click(await enabled())
    expect(await screen.findByText(m.error_forbidden())).toBeTruthy()
    await waitFor(async () => expect((await enabled()).getAttribute('aria-checked')).toBe('true'))
  })

  it('tries a failed download again, and says why that failed too', async () => {
    const failed: SubjectSelection = { ...ready, model: { state: 'failed', reason: 'the connection broke off' } }
    const { user } = openSubjects(() => failed, {
      'POST /api/admin/subjects/download': () => apiError(409, 'subjects_disabled'),
    })
    expect(await screen.findByText('the connection broke off')).toBeTruthy()
    expect(screen.getByText(m.model_import())).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.model_download() }))
    expect(await screen.findByText(m.error_subjects_disabled())).toBeTruthy()
  })

  it('shows why the model process stopped', async () => {
    openSubjects(() => ({ ...ready, runtimeError: 'elea-ml stopped' }))
    expect(await screen.findByText('elea-ml stopped')).toBeTruthy()
  })
})
