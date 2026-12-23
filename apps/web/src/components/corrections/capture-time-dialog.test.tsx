import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'
import { formatDay, formatMoment, formatMonth } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, applied, commandOf, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const june = [entry('a', '2024-06', 20), entry('b', '2024-06', 10), entry('c', '2024-06', 5, { capture: null })]
const taken = (day: number) => `2024-06-${String(day).padStart(2, '0')}T12:00:00.000000000`

function api(assets: readonly TimelineAsset[] = june, overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', assets.length)]),
    'GET /api/timeline?scope=all&month=2024-06': () => json(200, assets),
    ...Object.fromEntries(
      assets.slice(0, 3).map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))]),
    ),
    'POST /api/commands': applied,
    ...overrides,
  })
}

async function ready(...picked: string[]) {
  const { user } = renderApp('/')
  await waitFor(() => expect(document.querySelector('[data-asset-id="a"]')).toBeTruthy())
  for (const id of picked) {
    const tile = document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`)
    await user.click(within(tile?.parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  }
  await user.keyboard('t')
  return { user, dialog: within(await screen.findByRole('dialog', { name: m.correct_time_title() })) }
}

const save = { name: m.ui_save() }
const isDisabled = (button: HTMLElement) => button.hasAttribute('disabled')

describe('the capture time of several assets', () => {
  it('is shifted for those that have one, shown before it is saved, and undone', async () => {
    const calls = api()
    const { user, dialog } = await ready('a', 'b', 'c')

    expect(isDisabled(dialog.getByRole('button', save))).toBe(true)
    expect(dialog.getByText(m.correct_time_undated({ count: 1, shown: '1' }))).toBeTruthy()
    await user.click(dialog.getByRole('combobox', { name: m.correct_time_direction() }))
    await user.click(await screen.findByRole('option', { name: m.correct_time_earlier() }))
    await user.type(dialog.getByLabelText(m.correct_time_days()), '10')
    await user.type(dialog.getByLabelText(m.correct_time_hours()), '1')
    expect(await dialog.findByText(formatMoment('2024-05-31T11:00:00', 7200))).toBeTruthy()
    expect(dialog.getByText(formatMoment('2024-06-10T11:00:00', 7200))).toBeTruthy()
    // A click in the dialog is none on the tiles behind it.
    expect(screen.getByText(m.selection_count({ shown: '3' }))).toBeTruthy()
    await user.click(dialog.getByRole('button', save))

    await screen.findByText(m.correct_time_done({ count: 2, shown: '2' }))
    expect(commandsIn(calls)).toEqual([
      { type: 'shiftCaptureTime', assetIds: ['a', 'b'], seconds: -(10 * 24 + 1) * 3600 },
    ])
    expect(screen.queryByRole('toolbar', { name: m.selection_label() })).toBeNull()

    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    await screen.findByText(m.correction_undone())
    const [shift, undo] = calls.filter((call) => call.method === 'POST')
    expect(commandOf(undo).command).toEqual({ type: 'undoCorrection', commandId: commandOf(shift).id })
  })

  it('is not saved when a shift leads out of the years photos can be from', async () => {
    const calls = api()
    const { user, dialog } = await ready('a', 'b')

    await user.type(dialog.getByLabelText(m.correct_time_days()), '9999')
    expect(await dialog.findByText(m.error_invalid_capture_time())).toBeTruthy()
    expect(isDisabled(dialog.getByRole('button', save))).toBe(true)
    await user.keyboard('{Enter}')
    expect(commandsIn(calls)).toEqual([])
  })

  it('takes another time zone without moving the clock', async () => {
    const calls = api()
    const { user, dialog } = await ready('a', 'b')

    await user.click(dialog.getByRole('tab', { name: m.correct_time_offset() }))
    const zone = dialog.getByRole('combobox', { name: m.correct_time_zone() })
    await user.clear(zone)
    await user.type(zone, '+7')
    await user.click(await screen.findByRole('option', { name: /^UTC\+07:00/ }))
    expect(dialog.getByText(formatMoment(taken(10), 7 * 3600))).toBeTruthy()
    await user.click(dialog.getByRole('button', save))

    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([{ type: 'setCaptureOffset', assetIds: ['a', 'b'], offsetSeconds: 7 * 3600 }]),
    )
  })

  it('becomes one time for all, also for those without one', async () => {
    const calls = api()
    const { user, dialog } = await ready('a', 'c')

    await user.click(dialog.getByRole('tab', { name: m.correct_time_set() }))
    const time = dialog.getByLabelText(m.correct_time_time())
    await user.clear(time)
    await user.type(time, '25:00')
    await user.click(dialog.getByRole('button', save))
    expect(dialog.getByText(m.correct_time_time_invalid())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
    await user.clear(time)
    await user.type(time, '7:30 pm{Enter}')

    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        {
          type: 'setCaptureTime',
          assetIds: ['a', 'c'],
          local: '2024-06-20T19:30:00.000000000',
          offsetSeconds: 7200,
        },
      ]),
    )
  })

  it('goes back to the files', async () => {
    const calls = api()
    const { user, dialog } = await ready('a', 'b', 'c')

    await user.click(dialog.getByRole('button', { name: m.correct_time_reset_many() }))
    await screen.findByText(m.correct_time_reset_done())
    expect(commandsIn(calls)).toEqual([{ type: 'resetCaptureTime', assetIds: ['a', 'b', 'c'] }])
  })

  it('changes for every asset of a stack, so it stays together', async () => {
    const stack = { id: 'burst', size: 2 }
    const key = entry('a', '2024-06', 20, { stack })
    const calls = api([key], {
      'GET /api/timeline/stacks/burst?scope=all': () =>
        json(200, { id: 'burst', keyAssetId: 'a', assets: [key, entry('hidden', '2024-06', 21, { stack })] }),
    })
    const { user, dialog } = await ready('a')

    expect(dialog.getByText(m.correct_time_description_many({ count: 2, shown: '2' }))).toBeTruthy()
    await user.type(dialog.getByLabelText(m.correct_time_minutes()), '5')
    await user.click(dialog.getByRole('button', save))
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([{ type: 'shiftCaptureTime', assetIds: ['a', 'hidden'], seconds: 300 }]),
    )
  })

  it('is undone in every batch it was sent in', async () => {
    const many = Array.from({ length: 1001 }, (_, index) => entry(index === 0 ? 'a' : `x${index}`, '2024-06', 20))
    const calls = api(many)
    const { user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="a"]')).toBeTruthy())
    await user.click(screen.getByRole('button', { name: m.timeline_select_month({ month: formatMonth('2024-06') }) }))
    await user.keyboard('t')
    const dialog = within(await screen.findByRole('dialog', { name: m.correct_time_title() }))
    await user.type(dialog.getByLabelText(m.correct_time_minutes()), '5')
    await user.click(dialog.getByRole('button', save))
    await user.click(await screen.findByRole('button', { name: m.action_undo() }))

    await screen.findByText(m.correction_undone())
    const sent = calls.filter((call) => call.method === 'POST').map(commandOf)
    expect(sent.map(({ command }) => command.type)).toEqual([
      'shiftCaptureTime',
      'shiftCaptureTime',
      'undoCorrection',
      'undoCorrection',
    ])
    expect(sent.slice(2).map(({ command }) => 'commandId' in command && command.commandId)).toEqual(
      sent.slice(0, 2).map(({ id }) => id),
    )
  })
})

describe('the capture time of one asset', () => {
  const exact = entry('a', '2024-06', 20, {
    capture: { local: '2024-06-20T12:34:56.500000000', offsetSeconds: 7200, source: 'offset' },
  })

  it('keeps the fraction of a second while only the day changes', async () => {
    const calls = api([exact])
    const { user, dialog } = await ready('a')

    await user.click(dialog.getByRole('button', { name: new RegExp(formatDay('2024-06-20')) }))
    const year = await screen.findByRole('combobox', { name: m.date_year() })
    await user.click(year)
    await user.click(await screen.findByRole('option', { name: '1987' }))
    const day = document.querySelector<HTMLElement>('td[data-day="1987-06-20"] button')
    await user.click(day ?? document.body)
    await user.click(dialog.getByRole('button', save))

    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        {
          type: 'setCaptureTime',
          assetIds: ['a'],
          local: '1987-06-20T12:34:56.500000000',
          offsetSeconds: 7200,
        },
      ]),
    )
  })

  it('stays as it is when Escape leaves the time zone, which closes the dialog', async () => {
    const calls = api([exact])
    const { user, dialog } = await ready('a')

    await user.click(dialog.getByRole('combobox', { name: m.correct_time_zone() }))
    await user.keyboard('{Escape}')
    expect(dialog.getByRole<HTMLInputElement>('combobox', { name: m.correct_time_zone() }).value).toMatch(/^UTC\+02:00/)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.correct_time_title() })).toBeNull())
    expect(commandsIn(calls)).toEqual([])
  })

  it('needs a day when it had none', async () => {
    const calls = api()
    const { user, dialog } = await ready('c')

    await user.click(dialog.getByRole('button', save))
    expect(await dialog.findByText(m.correct_time_day_missing())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
  })

  it('says what the file says and goes back to it', async () => {
    const original = { local: taken(1), offsetSeconds: null, source: 'local' } as const
    const calls = api([exact], {
      'GET /api/assets/a': () => json(200, detail(exact, { captureCorrection: { original } })),
    })
    const { user, dialog } = await ready('a')

    expect(await dialog.findByText(m.correction_file({ value: formatMoment(original.local, null) }))).toBeTruthy()
    await user.click(dialog.getByRole('button', { name: m.correction_reset() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'resetCaptureTime', assetIds: ['a'] }]))
  })

  it('is corrected from the details, which then say what the file says', async () => {
    let corrected = false
    const calls = api([exact], {
      'GET /api/assets/a': () =>
        json(200, detail(exact, corrected ? { captureCorrection: { original: exact.capture } } : {})),
      'POST /api/commands': (call) => {
        corrected = true
        return applied(call)
      },
    })
    const { user } = renderApp('/photos/a')
    await screen.findByRole('button', { name: m.action_favourite() })
    await user.keyboard('i')
    const info = within(await screen.findByRole('complementary', { name: m.viewer_info() }))
    expect(await info.findByText(new RegExp(m.capture_source_offset()))).toBeTruthy()

    await user.click(info.getByRole('button', { name: m.action_correct_time() }))
    const dialog = within(await screen.findByRole('dialog', { name: m.correct_time_title() }))
    const time = dialog.getByLabelText(m.correct_time_time())
    await user.clear(time)
    await user.type(time, '10:00{Enter}')

    const original = formatMoment('2024-06-20T12:34:56', 7200)
    expect(await info.findByText(m.info_corrected({ value: original }))).toBeTruthy()
    expect(info.queryByText(new RegExp(m.capture_source_offset()))).toBeNull()
    expect(commandsIn(calls)).toEqual([
      { type: 'setCaptureTime', assetIds: ['a'], local: '2024-06-20T10:00:00.000000000', offsetSeconds: 7200 },
    ])
  })

  it('stays open when the server refuses it', async () => {
    api([exact], { 'POST /api/commands': (_: ApiCall) => apiError(404, 'assets_not_found') })
    const { user, dialog } = await ready('a')

    const time = dialog.getByLabelText(m.correct_time_time())
    await user.clear(time)
    await user.type(time, '10:00{Enter}')
    expect(await screen.findByText(m.error_assets_not_found())).toBeTruthy()
    expect(screen.getByRole('dialog', { name: m.correct_time_title() })).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.action_undo() })).toBeNull()
  })
})
