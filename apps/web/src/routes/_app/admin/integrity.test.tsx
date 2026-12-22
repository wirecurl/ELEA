import { screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const admin = { ...me, isAdmin: true }
const intact = { originals: 1200, checked: 400, lastCheckedAt: '2026-12-21T02:10:00Z', problems: [] }

async function openIntegrity(report: object = intact) {
  mockApi({
    'GET /api/me': () => json(200, admin),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/integrity': () => json(200, report),
  })
  renderApp('/admin/integrity')
  await screen.findByRole('region', { name: m.integrity_title() })
}

const problem = (index: number, change: object = {}) => ({
  sha256: index.toString(16).padStart(64, '0'),
  size: 3_100_000,
  problem: 'missing',
  checkedAt: '2026-12-21T02:11:00Z',
  verifiedAt: null,
  ...change,
})

const integrity = () => screen.getByRole('region', { name: m.integrity_title() })

describe('integrity', () => {
  it('reports calmly when nothing is wrong, with the time of the last check', async () => {
    await openIntegrity()

    expect(await within(integrity()).findByText(m.integrity_ok())).toBeTruthy()
    expect(
      within(integrity()).getByText(m.integrity_last_checked({ date: formatDateTime(intact.lastCheckedAt) }), {
        exact: false,
      }),
    ).toBeTruthy()
    expect(
      within(integrity()).getByText(m.integrity_progress({ checked: '400', originals: '1,200' }), { exact: false }),
    ).toBeTruthy()
  })

  it('says when nothing was checked yet', async () => {
    await openIntegrity({ originals: 0, checked: 0, lastCheckedAt: null, problems: [] })

    expect(await within(integrity()).findByText(m.integrity_never_checked(), { exact: false })).toBeTruthy()
  })

  it('lists missing and damaged originals with their checksum and when they were found', async () => {
    const problems = [
      problem(1),
      problem(2, { problem: 'wrongHash', verifiedAt: '2026-11-21T02:00:00Z' }),
      problem(3, { problem: 'unreadable' }),
      problem(4, { problem: 'wrongSize' }),
    ]
    await openIntegrity({ ...intact, problems })

    expect(await within(integrity()).findByText(m.integrity_problems({ count: 4, shown: '4' }))).toBeTruthy()
    expect(within(integrity()).queryByText(m.integrity_ok())).toBeNull()
    const items = within(
      screen.getByRole('list', { name: m.integrity_problems({ count: 4, shown: '4' }) }),
    ).getAllByRole('listitem')
    expect(items).toHaveLength(4)
    const [missing, damaged, unreadable, wrongSize] = items
    expect(within(missing).getByText(m.integrity_problem_missing())).toBeTruthy()
    expect(within(missing).getByText(problems[0].sha256)).toBeTruthy()
    expect(within(missing).getByText(m.integrity_never_intact(), { exact: false })).toBeTruthy()
    expect(
      within(missing).getByText(m.integrity_found({ date: formatDateTime(problems[0].checkedAt) }), { exact: false }),
    ).toBeTruthy()
    expect(within(damaged).getByText(m.integrity_problem_wrong_hash())).toBeTruthy()
    expect(
      within(damaged).getByText(m.integrity_intact_last({ date: formatDateTime('2026-11-21T02:00:00Z') }), {
        exact: false,
      }),
    ).toBeTruthy()
    expect(within(unreadable).getByText(m.integrity_problem_unreadable())).toBeTruthy()
    expect(within(wrongSize).getByText(m.integrity_problem_wrong_size())).toBeTruthy()
  })

  it('lists the first hundred of many problems and counts the rest', async () => {
    const problems = Array.from({ length: 103 }, (_, index) => problem(index))
    await openIntegrity({ ...intact, problems })

    const list = await screen.findByRole('list', { name: m.integrity_problems({ count: 103, shown: '103' }) })
    expect(within(list).getAllByRole('listitem')).toHaveLength(100)
    expect(within(integrity()).getByText(m.integrity_more({ count: 3, shown: '3' }))).toBeTruthy()
  })
})
