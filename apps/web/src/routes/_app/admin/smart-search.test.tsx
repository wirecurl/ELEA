import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { SmartSearch } from '@/lib/api/schema.gen'
import { formatBytes } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const admin = { ...me, isAdmin: true }
const ready: SmartSearch = { enabled: true, model: { state: 'ready' }, indexed: 1200, total: 1200, runtimeError: null }

function openSmartSearch(status: SmartSearch, handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, admin),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/smart-search': () => json(200, status),
    ...handlers,
  })
  const rendered = renderApp('/admin/smart-search')
  return { calls, ...rendered }
}

const section = () => screen.findByRole('region', { name: m.nav_smart_search() })
const enabled = () => screen.findByRole('switch', { name: m.smart_search_enabled() })

describe('smart search', () => {
  it('shows a ready model and how many photos were looked at', async () => {
    openSmartSearch(ready)

    expect(await within(await section()).findByText(m.smart_search_model_ready())).toBeTruthy()
    expect(screen.getByText(m.smart_search_indexed({ indexed: '1,200', total: '1,200' }))).toBeTruthy()
    expect(screen.queryByRole('progressbar')).toBeNull()
    expect((await enabled()).getAttribute('aria-checked')).toBe('true')
    expect(screen.queryByText(m.smart_search_import())).toBeNull()
  })

  it('shows indexing still under way', async () => {
    openSmartSearch({ ...ready, indexed: 300 })

    const shown = m.smart_search_indexed({ indexed: '300', total: '1,200' })
    expect(await screen.findByText(shown)).toBeTruthy()
    expect(screen.getByRole('progressbar', { name: shown }).getAttribute('aria-valuenow')).toBe('25')
  })

  it('turns smart search off', async () => {
    const { calls, user } = openSmartSearch(ready, {
      'PATCH /api/admin/smart-search': () => json(200, { ...ready, enabled: false }),
    })

    await user.click(await enabled())
    await waitFor(async () => expect((await enabled()).getAttribute('aria-checked')).toBe('false'))
    expect(calls.filter((call) => call.method === 'PATCH').map((call) => call.body)).toEqual([{ enabled: false }])
    expect(await screen.findByText(m.settings_saved())).toBeTruthy()
  })

  it('downloads a missing model on request, shows its progress, and how to import it offline', async () => {
    const downloading: SmartSearch = {
      ...ready,
      model: { state: 'downloading', done: 50_000_000, total: 600_000_000 },
      indexed: 0,
    }
    const { calls, user } = openSmartSearch(
      { ...ready, model: { state: 'missing' }, indexed: 0 },
      { 'POST /api/admin/smart-search/download': () => json(202, downloading) },
    )

    expect(await screen.findByText(m.smart_search_model_missing())).toBeTruthy()
    expect(screen.getByText(m.smart_search_import())).toBeTruthy()
    expect(screen.getByText('elea-server import-models <dir>')).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.smart_search_download() }))

    const shown = m.smart_search_model_downloading({ done: formatBytes(50_000_000), total: formatBytes(600_000_000) })
    expect(await screen.findByText(shown)).toBeTruthy()
    expect(screen.getByRole('progressbar', { name: shown })).toBeTruthy()
    expect(calls.filter((call) => call.method === 'POST')).toHaveLength(1)
  })

  it('says why the model could not be set up, and tries again', async () => {
    const { calls, user } = openSmartSearch(
      { ...ready, model: { state: 'failed', reason: 'model file has the wrong checksum' } },
      { 'POST /api/admin/smart-search/download': () => json(202, ready) },
    )

    expect(await screen.findByText(m.smart_search_model_failed())).toBeTruthy()
    expect(screen.getByText('model file has the wrong checksum')).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.smart_search_download() }))
    expect(await screen.findByText(m.smart_search_model_ready())).toBeTruthy()
    expect(calls.filter((call) => call.method === 'POST')).toHaveLength(1)
  })

  it('offers no download while smart search is off', async () => {
    openSmartSearch({ ...ready, enabled: false, model: { state: 'missing' } })

    expect(await screen.findByText(m.smart_search_model_missing())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.smart_search_download() })).toBeNull()
  })

  it('shows why the model process stopped', async () => {
    openSmartSearch({ ...ready, runtimeError: 'elea-ml stopped: signal: 9 (SIGKILL)' })

    expect(await screen.findByText(m.smart_search_runtime_error())).toBeTruthy()
    expect(screen.getByText('elea-ml stopped: signal: 9 (SIGKILL)')).toBeTruthy()
  })

  it('says why a change failed', async () => {
    const { user } = openSmartSearch(ready, { 'PATCH /api/admin/smart-search': () => apiError(403, 'forbidden') })

    await user.click(await enabled())
    expect(await screen.findByText(m.error_forbidden())).toBeTruthy()
    expect((await enabled()).getAttribute('aria-checked')).toBe('true')
  })
})
