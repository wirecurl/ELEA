import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { TextRecognition } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

const reading: TextRecognition = {
  enabled: true,
  model: { state: 'ready' },
  read: 300,
  total: 1200,
  withText: 41,
  runtimeError: null,
}

function openTexts(status: () => TextRecognition, handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, { ...me, isAdmin: true }),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/text-recognition': () => json(200, status()),
    ...handlers,
  })
  return { calls, ...renderApp('/admin/text-recognition') }
}

const enabled = () => screen.findByRole('switch', { name: m.text_recognition_enabled() })

describe('text in photos', () => {
  it('shows how far it has come and how many photos have text, and follows it', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    let status = reading
    openTexts(() => status)

    const shown = m.text_recognition_read({ read: '300', total: '1,200' })
    expect((await screen.findByRole('progressbar', { name: shown })).getAttribute('aria-valuenow')).toBe('25')
    expect(screen.getByText(m.text_recognition_found({ count: 41, shown: '41' }))).toBeTruthy()

    status = { ...reading, read: 1200, withText: 160 }
    await vi.advanceTimersByTimeAsync(5_000)
    expect(await screen.findByText(m.text_recognition_found({ count: 160, shown: '160' }))).toBeTruthy()
    expect(screen.queryByRole('progressbar')).toBeNull()
  })

  it('turns off and says so', async () => {
    const { calls, user } = openTexts(() => reading, {
      'PATCH /api/admin/text-recognition': () => json(200, { ...reading, enabled: false }),
    })
    await user.click(await enabled())
    await waitFor(async () => expect((await enabled()).getAttribute('aria-checked')).toBe('false'))
    expect(calls.filter(({ method }) => method === 'PATCH').map(({ body }) => body)).toEqual([{ enabled: false }])
    expect(await screen.findByText(m.settings_saved())).toBeTruthy()
  })

  it('tries a failed download again, and says why that failed too', async () => {
    const failed: TextRecognition = { ...reading, model: { state: 'failed', reason: 'the connection broke off' } }
    const { user } = openTexts(() => failed, {
      'POST /api/admin/text-recognition/download': () => apiError(409, 'text_recognition_disabled'),
    })
    expect(await screen.findByText('the connection broke off')).toBeTruthy()
    expect(screen.getByText(m.model_import())).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.model_download() }))
    expect(await screen.findByText(m.error_text_recognition_disabled())).toBeTruthy()
  })

  it('deletes the text only once that is confirmed', async () => {
    const none: TextRecognition = { ...reading, enabled: false, read: 0, withText: 0 }
    const { calls, user } = openTexts(() => reading, {
      'DELETE /api/admin/text-recognition': () => json(200, none),
    })
    const ask = async () => user.click(await screen.findByRole('button', { name: m.text_recognition_delete_open() }))
    const deleted = () => calls.filter(({ method }) => method === 'DELETE')

    await ask()
    const dialog = await screen.findByRole('alertdialog', { name: m.text_recognition_delete_title() })
    await user.click(within(dialog).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(deleted()).toHaveLength(0)

    await ask()
    await user.click(await screen.findByRole('button', { name: m.text_recognition_delete_submit() }))
    expect(await screen.findByText(m.text_recognition_deleted())).toBeTruthy()
    expect(deleted()).toHaveLength(1)
    expect((await enabled()).getAttribute('aria-checked')).toBe('false')
    expect(screen.queryByRole('button', { name: m.text_recognition_delete_open() })).toBeNull()
  })

  it('shows why the model process stopped, and offers no download while off', async () => {
    openTexts(() => ({ ...reading, enabled: false, model: { state: 'missing' }, runtimeError: 'elea-ml stopped' }))
    expect(await screen.findByText('elea-ml stopped')).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.model_download() })).toBeNull()
  })
})
