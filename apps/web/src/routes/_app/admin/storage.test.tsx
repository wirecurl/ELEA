import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const GB = 1_000_000_000
const volume = { data: true, derived: true, total: 1000 * GB, free: 400 * GB, reserve: 2 * GB, level: 'enough' }
const usage = {
  measuredAt: '2026-12-21T02:10:00Z',
  originals: 300 * GB,
  uploads: 0,
  database: GB,
  snapshots: 14 * GB,
  thumbnails: 60 * GB,
  transcodes: 20 * GB,
  faces: 2 * GB,
  mapTiles: GB,
  models: 2 * GB,
}

async function openStorage(...reports: object[]) {
  const answers = [...reports]
  mockApi({
    'GET /api/me': () => json(200, { ...me, isAdmin: true }),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/storage': () => json(200, answers.length > 1 ? (answers.shift() ?? {}) : (answers[0] ?? {})),
  })
  renderApp('/admin/storage')
  return screen.findByRole('region', { name: m.storage_title() })
}

describe('storage', () => {
  it('shows how full the disk is and what takes up how much', async () => {
    const page = await openStorage({ volumes: [volume], usage })

    expect(await within(page).findByText(m.storage_free({ free: '400 GB', total: '1 TB' }))).toBeTruthy()
    expect(within(page).getByRole('progressbar', { name: m.storage_volume_all() }).getAttribute('aria-valuenow')).toBe(
      '60',
    )
    expect(within(page).getByText(m.storage_shares({ own: '400 GB', others: '200 GB' }))).toBeTruthy()
    const parts = within(within(page).getByRole('list', { name: m.storage_usage_title() })).getAllByRole('listitem')
    expect(parts).toHaveLength(9)
    expect(parts[0]?.textContent).toContain(m.storage_originals())
    expect(parts[0]?.textContent).toContain('300 GB')
    expect(within(page).getByText(m.storage_measured({ date: formatDateTime(usage.measuredAt) }))).toBeTruthy()
    expect(within(page).queryByRole('alert')).toBeNull()
    expect(screen.getByRole('link', { name: m.nav_storage() }).getAttribute('data-active')).not.toBeNull()
  })

  it('counts each file on the disk it lies on when there are two', async () => {
    const page = await openStorage({
      volumes: [
        { ...volume, derived: false },
        { ...volume, data: false, total: 200 * GB, free: 100 * GB, level: 'derivedWaits' },
      ],
      usage,
    })

    expect(await within(page).findByText(m.storage_shares({ own: '315 GB', others: '285 GB' }))).toBeTruthy()
    expect(within(page).getByText(m.storage_shares({ own: '85 GB', others: '15 GB' }))).toBeTruthy()
    expect(within(page).getByRole('progressbar', { name: m.storage_volume_data() })).toBeTruthy()
    expect(within(page).getByRole('progressbar', { name: m.storage_volume_derived() })).toBeTruthy()
    expect(within(page).getByRole('alert').textContent).toContain(m.storage_derived_waits())
  })

  it.each([
    ['low', m.storage_low],
    ['full', m.storage_full],
  ])('says what a disk that is %s means', async (level, title) => {
    const page = await openStorage({ volumes: [{ ...volume, level }], usage })

    expect((await within(page).findByRole('alert')).textContent).toContain(title())
  })

  it('asks again while the files are measured, and shows the disks meanwhile', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      const page = await openStorage({ volumes: [volume], usage: null }, { volumes: [volume], usage })

      expect(await within(page).findByText(m.storage_measuring())).toBeTruthy()
      expect(within(page).getByRole('progressbar', { name: m.storage_volume_all() })).toBeTruthy()
      await vi.advanceTimersByTimeAsync(2_000)
      await waitFor(() => expect(within(page).getByRole('list', { name: m.storage_usage_title() })).toBeTruthy())
    } finally {
      vi.useRealTimers()
    }
  })

  it('says when the disks do not tell their free space', async () => {
    const page = await openStorage({ volumes: [], usage })

    expect(await within(page).findByText(m.storage_unknown())).toBeTruthy()
  })
})
