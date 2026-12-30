import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { POLL_MS } from '@/components/admin/jobs-section'
import type { JobQueue, JobQueueName } from '@/lib/api/schema.gen'
import { formatDateTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
})

const queue = (name: JobQueueName, change: Partial<JobQueue> = {}): JobQueue => ({
  name,
  enabled: true,
  paused: false,
  running: 0,
  waiting: 0,
  failed: 0,
  lastFailure: null,
  obstacle: null,
  actions: ['run', 'pause'],
  ...change,
})
const failedAt = '2026-12-30T10:00:00Z'
const broken = queue('pictures', {
  running: 2,
  waiting: 1234,
  failed: 3,
  lastFailure: { message: 'vips: cannot read the file', failedAt },
  actions: ['retry'],
})
const duplicates = queue('duplicates')

async function openJobs(handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({
    'GET /api/me': () => json(200, { ...me, isAdmin: true }),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/admin/jobs': () => json(200, [broken, duplicates]),
    ...handlers,
  })
  const rendered = renderApp('/admin/jobs')
  await screen.findByRole('list', { name: m.nav_jobs() })
  return { calls, ...rendered }
}

const row = (name: string) => screen.getByRole('listitem', { name })

describe('Jobs', () => {
  it('tells how each queue stands and offers only what it can do', async () => {
    await openJobs()

    const pictures = within(row(m.jobs_pictures()))
    expect(pictures.getByText(m.jobs_running())).toBeTruthy()
    expect(pictures.getByText(m.jobs_counts({ running: '2', waiting: '1,234' }))).toBeTruthy()
    expect(pictures.getByText(m.jobs_failed({ count: 3, shown: '3', date: formatDateTime(failedAt) }))).toBeTruthy()
    expect(pictures.getByText('vips: cannot read the file')).toBeTruthy()
    expect(pictures.getAllByRole('button').map((button) => button.textContent)).toEqual([m.jobs_retry()])

    const name = m.nav_duplicates()
    const idle = within(row(name))
    expect(idle.queryByText(m.jobs_running())).toBeNull()
    expect(idle.queryByText(m.jobs_counts({ running: '0', waiting: '0' }))).toBeNull()
    expect(idle.getAllByRole('button').map((button) => button.getAttribute('aria-label'))).toEqual([
      m.jobs_run({ name }),
      m.jobs_pause({ name }),
    ])
  })

  it('names every queue', async () => {
    const names: Record<JobQueueName, string> = {
      pictures: m.jobs_pictures(),
      videos: m.jobs_videos(),
      imports: m.jobs_imports(),
      search: m.nav_smart_search(),
      faces: m.nav_faces(),
      text: m.nav_text_recognition(),
      duplicates: m.nav_duplicates(),
      places: m.jobs_places(),
      metadata: m.jobs_metadata(),
      copies: m.jobs_copies(),
      guests: m.nav_admin_guests(),
      snapshots: m.nav_backups(),
      integrity: m.nav_integrity(),
      maintenance: m.jobs_maintenance(),
    }
    const all = Object.keys(names).map((name) => queue(name as JobQueueName)) // `names` has every key and no other.
    await openJobs({ 'GET /api/admin/jobs': () => json(200, all) })

    const list = within(screen.getByRole('list', { name: m.nav_jobs() }))
    expect(list.getAllByRole('listitem').map((item) => item.getAttribute('aria-label'))).toEqual(Object.values(names))
  })

  it('says what is off and what jobs wait for', async () => {
    await openJobs({
      'GET /api/admin/jobs': () =>
        json(200, [
          queue('faces', { enabled: false, actions: ['pause'] }),
          queue('videos', { waiting: 1, obstacle: 'space' }),
          queue('metadata', { waiting: 1, obstacle: 'originals' }),
        ]),
    })

    expect(within(row(m.nav_faces())).getByText(m.jobs_off())).toBeTruthy()
    expect(within(row(m.jobs_videos())).getByText(m.jobs_obstacle_space())).toBeTruthy()
    expect(within(row(m.jobs_metadata())).getByText(m.jobs_obstacle_originals())).toBeTruthy()
  })

  it('runs a queue', async () => {
    const { calls, user } = await openJobs({
      'POST /api/admin/jobs/duplicates/run': () => json(202, [broken, { ...duplicates, waiting: 1 }]),
    })
    const name = m.nav_duplicates()

    await user.click(screen.getByRole('button', { name: m.jobs_run({ name }) }))

    expect(await screen.findByText(m.jobs_run_done({ name }))).toBeTruthy()
    expect(within(row(name)).getByText(m.jobs_counts({ running: '0', waiting: '1' }))).toBeTruthy()
    expect(calls.filter((call) => call.method === 'POST')).toHaveLength(1)
  })

  it('pauses a queue and lets it go on', async () => {
    let paused = false
    const queues = () => [broken, { ...duplicates, paused, actions: paused ? ['resume'] : ['run', 'pause'] }]
    const { calls, user } = await openJobs({
      'GET /api/admin/jobs': () => json(200, queues()),
      'PATCH /api/admin/jobs/duplicates': () => {
        paused = !paused
        return json(200, queues())
      },
    })
    const name = m.nav_duplicates()

    await user.click(screen.getByRole('button', { name: m.jobs_pause({ name }) }))
    expect(await screen.findByText(m.jobs_pause_done({ name }))).toBeTruthy()
    expect(within(row(name)).getByText(m.jobs_paused())).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.jobs_run({ name }) })).toBeNull()

    await user.click(screen.getByRole('button', { name: m.jobs_resume({ name }) }))
    expect(await screen.findByText(m.jobs_resume_done({ name }))).toBeTruthy()
    expect(within(row(name)).queryByText(m.jobs_paused())).toBeNull()
    expect(calls.filter((call) => call.method === 'PATCH').map((call) => call.body)).toEqual([
      { paused: true },
      { paused: false },
    ])
  })

  it('tries again what failed', async () => {
    const { user } = await openJobs({
      'POST /api/admin/jobs/pictures/retry': () =>
        json(202, [{ ...broken, failed: 0, lastFailure: null, actions: [] }, duplicates]),
    })

    await user.click(screen.getByRole('button', { name: m.jobs_retry() }))

    expect(await screen.findByText(m.jobs_retry_done({ name: m.jobs_pictures() }))).toBeTruthy()
    expect(screen.queryByText('vips: cannot read the file')).toBeNull()
  })

  it('says why a queue cannot run and reads the queues again', async () => {
    let paused = false
    const { user } = await openJobs({
      'GET /api/admin/jobs': () =>
        json(200, [{ ...duplicates, paused, actions: paused ? ['resume'] : ['run', 'pause'] }]),
      'POST /api/admin/jobs/duplicates/run': () => {
        paused = true
        return apiError(409, 'jobs_paused')
      },
    })
    const name = m.nav_duplicates()

    await user.click(screen.getByRole('button', { name: m.jobs_run({ name }) }))

    expect(await screen.findByText(m.error_jobs_paused())).toBeTruthy()
    expect(await within(row(name)).findByText(m.jobs_paused())).toBeTruthy()
  })

  it('follows the queues', async () => {
    let waiting = 5
    await openJobs({ 'GET /api/admin/jobs': () => json(200, [{ ...duplicates, waiting }]) })
    expect(screen.getByText(m.jobs_counts({ running: '0', waiting: '5' }))).toBeTruthy()

    waiting = 4

    await waitFor(() => expect(screen.getByText(m.jobs_counts({ running: '0', waiting: '4' }))).toBeTruthy(), {
      timeout: POLL_MS * 2,
    })
  })

  it('offers to load the queues again after a failure', async () => {
    mockApi({
      'GET /api/me': () => json(200, { ...me, isAdmin: true }),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      'GET /api/admin/jobs': () => apiError(403, 'forbidden'),
    })
    renderApp('/admin/jobs')

    expect(await screen.findByText(m.error_forbidden())).toBeTruthy()
  })
})
