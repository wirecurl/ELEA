import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { POLL_MS } from '@/components/admin/jobs-section'
import type { JobQueue, JobQueueName, JobSchedule } from '@/lib/api/schema.gen'
import { formatDateTime, formatHour, formatTime } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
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
  schedule: null,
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
      folder: m.jobs_folder(),
      search: m.nav_smart_search(),
      faces: m.nav_faces(),
      text: m.nav_text_recognition(),
      subjects: m.nav_subjects(),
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

  it('says that guests wait only where the videos are paused', async () => {
    const videos = { ...duplicates, name: 'videos' as const }
    const { user } = await openJobs({
      'GET /api/admin/jobs': () => json(200, [duplicates, videos]),
      'PATCH /api/admin/jobs/videos': () => json(200, [duplicates, { ...videos, paused: true, actions: ['resume'] }]),
      'PATCH /api/admin/jobs/duplicates': () =>
        json(200, [{ ...duplicates, paused: true, actions: ['resume'] }, videos]),
    })

    await user.click(screen.getByRole('button', { name: m.jobs_pause({ name: m.jobs_videos() }) }))
    expect(await screen.findByText(m.jobs_pause_done_videos({ name: m.jobs_videos() }))).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.jobs_pause({ name: m.nav_duplicates() }) }))
    expect(await screen.findByText(m.jobs_pause_done({ name: m.nav_duplicates() }))).toBeTruthy()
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

describe('Schedules', () => {
  beforeEach(() => vi.stubEnv('TZ', 'Europe/Berlin'))

  const nextAt = '2026-12-31T02:00:00Z'
  const daily = (change: Partial<JobSchedule> = {}): JobSchedule => ({
    enabled: true,
    at: '03:00',
    nextAt,
    offsetSeconds: 3600,
    folder: null,
    ...change,
  })
  const off = daily({ enabled: false, nextAt: null })
  const icloud = { folder: 'icloud/2026', library: null, userId: me.id, userName: me.name }
  const folderQueue = (schedule: JobSchedule) =>
    queue('folder', { enabled: schedule.enabled, actions: ['pause'], schedule })
  const configured = { 'GET /api/admin/import-folder': () => json(200, { configured: true, open: false }) }

  /** Opens the page with one queue, which every change answers with `after`. */
  async function openSchedule(before: JobQueue, after = before, handlers: Parameters<typeof mockApi>[0] = {}) {
    const opened = await openJobs({
      'GET /api/admin/jobs': () => json(200, [before]),
      [`PATCH /api/admin/jobs/${before.name}`]: () => json(200, [after]),
      ...configured,
      ...handlers,
    })
    const name = screen.getAllByRole('listitem').at(-1)?.getAttribute('aria-label') ?? ''
    await opened.user.click(screen.getByRole('button', { name: m.schedule_of({ name }) }))
    const dialog = within(await screen.findByRole('dialog'))
    const sent = () => opened.calls.filter((call) => call.method === 'PATCH').map((call) => call.body)
    return { ...opened, name, dialog, sent }
  }

  it('tells when a queue starts by itself, and offers it only where there is a time', async () => {
    await openJobs({
      'GET /api/admin/jobs': () =>
        json(200, [
          queue('integrity', { schedule: daily() }),
          queue('imports', { schedule: off }),
          folderQueue(daily({ folder: { ...icloud, folder: '' } })),
          duplicates,
        ]),
    })

    const next = m.schedule_daily({ time: formatTime('03:00'), next: formatDateTime(nextAt) })
    expect(within(row(m.nav_integrity())).getByText(next)).toBeTruthy()
    expect(within(row(m.jobs_imports())).getByText(`${m.schedule_none()} ${m.schedule_immich_only()}`)).toBeTruthy()
    const from = m.schedule_folder_of({ folder: m.import_server_root(), name: me.name })
    expect(within(row(m.jobs_folder())).getByText(`${next} ${from}`)).toBeTruthy()
    const name = m.nav_duplicates()
    expect(within(row(name)).queryByRole('button', { name: m.schedule_of({ name }) })).toBeNull()
  })

  it('says whose time it is where the clock of the server shows another', async () => {
    const elsewhere = daily({ offsetSeconds: 0, at: '02:00' })
    const { user, name, dialog } = await openSchedule(queue('integrity', { schedule: elsewhere }))
    const text = { time: formatTime('02:00'), next: formatDateTime(nextAt) }

    expect(dialog.getByText(m.schedule_time_hint({ time: formatTime('03:00') }))).toBeTruthy()
    await user.click(dialog.getByRole('combobox', { name: m.schedule_hour() }))
    await user.click(await screen.findByRole('option', { name: formatHour(23) }))
    expect(dialog.getByText(m.schedule_time_hint({ time: formatTime('00:00') }))).toBeTruthy()

    await user.click(dialog.getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(within(row(name)).getByText(m.schedule_daily_elsewhere(text))).toBeTruthy()
  })

  it('says nothing of whose time it is where both clocks agree', async () => {
    const { dialog } = await openSchedule(queue('integrity', { schedule: daily() }))

    expect(dialog.queryByText(/time zone/)).toBeNull()
  })

  it('changes the time and sends nothing else', async () => {
    const before = queue('integrity', { schedule: daily({ at: '03:07' }) })
    const after = queue('integrity', { schedule: daily({ at: '14:07' }) })
    const { user, name, dialog, sent } = await openSchedule(before, after)
    const save = dialog.getByRole('button', { name: m.ui_save() })
    expect(save).toHaveProperty('disabled', true)
    // A time between the five minutes the choice offers stays as it was set.
    expect(dialog.getByRole('combobox', { name: m.schedule_minute() }).textContent).toContain('07')

    await user.click(dialog.getByRole('combobox', { name: m.schedule_hour() }))
    await user.click(await screen.findByRole('option', { name: formatHour(14) }))
    await user.click(save)

    expect(await screen.findByText(m.schedule_saved({ name }))).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(sent()).toEqual([{ schedule: { at: '14:07' } }])
    const next = m.schedule_daily({ time: formatTime('14:07'), next: formatDateTime(nextAt) })
    expect(within(row(name)).getByText(next)).toBeTruthy()
  })

  it('turns a schedule off', async () => {
    const { user, name, dialog, sent } = await openSchedule(
      queue('integrity', { schedule: daily() }),
      queue('integrity', { schedule: off }),
    )

    await user.click(dialog.getByRole('switch', { name: m.schedule_enabled() }))
    await user.click(dialog.getByRole('button', { name: m.ui_save() }))

    expect(await within(row(name)).findByText(m.schedule_none())).toBeTruthy()
    expect(sent()).toEqual([{ schedule: { enabled: false } }])
  })

  it('turns the import of a folder on only with a folder', async () => {
    const { user, dialog, sent } = await openSchedule(
      folderQueue(off),
      folderQueue(daily({ folder: { ...icloud, folder: 'icloud' } })),
      { 'GET /api/imports/folders': () => json(200, { folders: ['icloud'], files: 0 }) },
    )
    const save = dialog.getByRole('button', { name: m.ui_save() })
    expect(await dialog.findByText(m.schedule_folder_none())).toBeTruthy()
    expect(dialog.getByText(m.schedule_folder_yours())).toBeTruthy()

    await user.click(dialog.getByRole('switch', { name: m.schedule_enabled() }))
    expect(save).toHaveProperty('disabled', true)
    await user.click(dialog.getByRole('button', { name: m.schedule_folder_choose() }))
    await user.click(await screen.findByRole('button', { name: 'icloud' }))
    await user.click(screen.getByRole('button', { name: m.schedule_folder_take() }))
    expect(await dialog.findByText('icloud')).toBeTruthy()
    await user.click(save)

    await waitFor(() =>
      expect(sent()).toEqual([{ schedule: { enabled: true, folder: { folder: 'icloud', library: null } } }]),
    )
  })

  it('says whose photos they are before another admin takes the import over', async () => {
    const theirs = { ...icloud, userId: 'another', userName: 'Ben' }
    const { user, dialog, sent } = await openSchedule(folderQueue(daily({ folder: theirs })), undefined, {
      'GET /api/libraries': () => json(200, [personal, { ...personal, id: 'shared', kind: 'shared' }]),
    })

    expect(await dialog.findByText(m.schedule_folder_theirs({ name: 'Ben' }))).toBeTruthy()
    expect(dialog.getByText('icloud / 2026')).toBeTruthy()
    await user.click(await dialog.findByRole('combobox', { name: m.import_library() }))
    await user.click(await screen.findByRole('option', { name: m.import_library_shared() }))
    await user.click(dialog.getByRole('button', { name: m.ui_save() }))

    await waitFor(() =>
      expect(sent()).toEqual([{ schedule: { folder: { folder: 'icloud/2026', library: 'shared' } } }]),
    )
  })

  it('offers no folder where the server has none', async () => {
    const { dialog } = await openSchedule(folderQueue(off), undefined, {
      'GET /api/admin/import-folder': () => json(200, { configured: false, open: false }),
    })

    expect(await dialog.findByText(m.import_folder_unset())).toBeTruthy()
    expect(dialog.queryByRole('button', { name: m.schedule_folder_choose() })).toBeNull()
  })

  it('keeps the dialog open and says why a change failed', async () => {
    const { user, dialog } = await openSchedule(folderQueue(daily({ folder: icloud })), undefined, {
      'PATCH /api/admin/jobs/folder': () => apiError(404, 'import_folder_not_found'),
    })

    await user.click(dialog.getByRole('switch', { name: m.schedule_enabled() }))
    await user.click(dialog.getByRole('button', { name: m.ui_save() }))

    expect(await dialog.findByText(m.error_import_folder_not_found())).toBeTruthy()
  })
})
