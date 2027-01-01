import { screen, waitFor, within } from '@testing-library/react'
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

const part = (name: string) => screen.getByRole('region', { name })
const enabled = () => screen.findByRole('switch', { name: m.subjects_enabled() })

const progressOf = (name: string) => within(part(name)).getByRole('progressbar').getAttribute('aria-valuenow')

describe('the selection of subjects', () => {
  it('says where the models come from and how large they are before it is turned on', async () => {
    openSubjects(() => off)
    expect((await enabled()).getAttribute('aria-checked')).toBe('false')
    expect(screen.getByText(m.subjects_licence())).toBeTruthy()
    expect(screen.getByRole('link', { name: m.subjects_licence_link() }).getAttribute('href')).toBe(
      'https://github.com/ZhengPeng7/BiRefNet',
    )
    expect(screen.getByText(m.subjects_model_size({ size: '224 MB' }))).toBeTruthy()
    expect(screen.getByText(m.subjects_sky_licence())).toBeTruthy()
    expect(
      within(part(m.subjects_sky()))
        .getAllByRole('link')
        .map((link) => link.getAttribute('href')),
    ).toEqual([
      'https://github.com/tue-mps/eomt',
      'https://github.com/xiongzhu666/Sky-Segmentation-and-Post-processing',
    ])
    expect(screen.getByText(m.subjects_sky_size({ size: '271.9 MB' }))).toBeTruthy()
    expect(screen.getByText(m.subjects_enabled_download({ size: '495.9 MB' }))).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.model_download() })).toBeNull()
  })

  it('counts only what is missing for the download', async () => {
    openSubjects(() => ({ ...off, model: { state: 'ready' } }))
    expect(await screen.findByText(m.subjects_enabled_download({ size: '271.9 MB' }))).toBeTruthy()
  })

  it('says nothing of a download where all models are there', async () => {
    openSubjects(() => ({ ...ready, enabled: false }))
    await enabled()
    expect(screen.queryByText(/^Turning it on downloads/)).toBeNull()
  })

  it('shows a download that failed before as missing models while it is off', async () => {
    const failed = { state: 'failed', reason: 'the connection broke off' } as const
    openSubjects(() => ({ ...off, model: failed, sky: failed }))
    await enabled()
    expect(within(part(m.subjects_subject())).getByText(m.model_missing())).toBeTruthy()
    expect(within(part(m.subjects_sky())).getByText(m.models_missing())).toBeTruthy()
    expect(screen.getByText(m.subjects_sky_size({ size: '271.9 MB' }))).toBeTruthy()
    expect(screen.queryByText('the connection broke off')).toBeNull()
  })

  it('turns on without another question, and follows the download until the model is there', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    let status = off
    const { calls, user } = openSubjects(() => status, {
      'PATCH /api/admin/subjects': () => {
        status = {
          ...off,
          enabled: true,
          model: { state: 'downloading', done: 56_000_000, total: 224_000_000 },
          sky: { state: 'downloading', done: 0, total: 272_000_000 },
        }
        return json(200, status)
      },
    })
    await user.click(await enabled())
    await waitFor(() => expect(progressOf(m.subjects_subject())).toBe('25'))
    expect(progressOf(m.subjects_sky())).toBe('0')
    expect(calls.filter(({ method }) => method === 'PATCH').map(({ body }) => body)).toEqual([{ enabled: true }])
    expect(await screen.findByText(m.settings_saved())).toBeTruthy()

    status = { ...ready, sky: { state: 'downloading', done: 136_000_000, total: 272_000_000 } }
    await vi.advanceTimersByTimeAsync(1_000)
    await waitFor(() => expect(within(part(m.subjects_subject())).getByText(m.model_ready())).toBeTruthy())
    expect(progressOf(m.subjects_sky())).toBe('50')
    expect(screen.getByText(m.model_import())).toBeTruthy()

    status = ready
    await vi.advanceTimersByTimeAsync(1_000)
    expect(await screen.findByText(m.models_ready())).toBeTruthy()
    expect(screen.queryByText(m.model_import())).toBeNull()
  })

  it('says what is missing where it was on before the sky, and downloads that only when asked', async () => {
    let status: SubjectSelection = { ...ready, sky: { state: 'missing' } }
    const { calls, user } = openSubjects(() => status, {
      'POST /api/admin/subjects/download': () => {
        status = { ...status, sky: { state: 'downloading', done: 68_000_000, total: 272_000_000 } }
        return json(202, status)
      },
    })
    expect(await screen.findByText(m.subjects_sky_missing({ size: '271.9 MB' }))).toBeTruthy()
    expect(within(part(m.subjects_subject())).getByText(m.model_ready())).toBeTruthy()
    expect(within(part(m.subjects_subject())).queryByRole('button')).toBeNull()
    expect(calls.filter(({ method }) => method !== 'GET')).toEqual([])
    await user.click(within(part(m.subjects_sky())).getByRole('button', { name: m.models_download() }))
    await waitFor(() => expect(progressOf(m.subjects_sky())).toBe('25'))
  })

  it('tells a failed download for the sky from the model for the subject, which is there', async () => {
    openSubjects(() => ({ ...ready, sky: { state: 'failed', reason: 'skyseg.onnx is not the published file' } }))
    expect(await screen.findByText('skyseg.onnx is not the published file')).toBeTruthy()
    expect(within(part(m.subjects_sky())).getByText(m.models_failed())).toBeTruthy()
    expect(screen.getByText(m.subjects_sky_missing({ size: '271.9 MB' }))).toBeTruthy()
    expect(within(part(m.subjects_subject())).getByText(m.model_ready())).toBeTruthy()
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
