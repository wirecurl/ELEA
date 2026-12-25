import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Preset, PresetImport } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal } from '@/test/timeline'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const preset = (id: string, name: string, group: string | null, extra: Partial<Preset> = {}): Preset => ({
  id,
  name,
  group,
  adjustments: { contrast: 10 },
  notes: [],
  createdAt: '2026-12-01T10:00:00Z',
  ...extra,
})
const STORED = [
  preset('1', 'Warm', 'Travel'),
  preset('2', 'Cold', 'Travel', { notes: [{ kind: 'grain' }] }),
  preset('3', 'Alone', null),
]

async function openPresets(stored: Preset[], handlers: Parameters<typeof mockApi>[0] = {}) {
  const calls = mockApi({
    ...shellApi(),
    'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/devices': () => json(200, []),
    'GET /api/me/deleted-files': () => json(200, { count: 0 }),
    'GET /api/me/notice-settings': () => json(200, { trashed: true }),
    'GET /api/auth/oidc/providers': () => json(200, []),
    'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
    'GET /api/exports': () => json(200, []),
    'GET /api/presets': () => json(200, stored),
    ...handlers,
  })
  const { user } = renderApp('/account')
  const section = await screen.findByRole('region', { name: m.presets_title() })
  await waitFor(() => expect(within(section).queryByRole('status')).toBeNull())
  return { calls, user, section }
}

const group = (section: HTMLElement, name: string) =>
  within(section).getByRole('button', { name: new RegExp(`^${name}`) })
const sent = (calls: ApiCall[], method: string, path: string) =>
  calls.filter((call) => call.method === method && call.path.startsWith(path)).map(({ body }) => body)

describe('the presets of a user', () => {
  it('are listed by group with what they leave out', async () => {
    const { user, section } = await openPresets(STORED)
    expect(within(section).queryByText('Cold')).toBeNull()

    await user.click(group(section, 'Travel'))
    const names = within(section)
      .getAllByRole('listitem')
      .map((item) => item.textContent)
    expect(names).toEqual([`Cold${m.preset_left_out({ notes: m.preset_note_grain() })}`, 'Warm'])
    await user.click(group(section, m.presets_ungrouped()))
    expect(within(section).getByText('Alone')).toBeTruthy()
  })

  it('can be renamed and moved to another group', async () => {
    const { calls, user, section } = await openPresets(STORED, {
      'PATCH /api/presets/3': () => json(200, preset('3', 'Together', 'Travel')),
    })
    await user.click(group(section, m.presets_ungrouped()))
    await user.click(within(section).getByRole('button', { name: m.presets_menu({ name: 'Alone' }) }))
    await user.click(await screen.findByRole('menuitem', { name: m.presets_edit() }))
    const dialog = await screen.findByRole('dialog', { name: m.presets_edit_title() })
    const name = within(dialog).getByRole('textbox', { name: m.name() })
    await user.clear(name)
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))
    expect(within(dialog).getByText(m.name_missing())).toBeTruthy()
    await user.type(name, ' Together ')
    await user.click(within(dialog).getByRole('combobox', { name: m.preset_group() }))
    await user.click(await screen.findByRole('option', { name: 'Travel' }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(sent(calls, 'PATCH', '/api/presets/3')).toEqual([{ name: 'Together', group: 'Travel' }])
  })

  it('stay in the dialog when renaming fails', async () => {
    const { user, section } = await openPresets(STORED, {
      'PATCH /api/presets/3': () => apiError(404, 'preset_not_found'),
    })
    await user.click(group(section, m.presets_ungrouped()))
    await user.click(within(section).getByRole('button', { name: m.presets_menu({ name: 'Alone' }) }))
    await user.click(await screen.findByRole('menuitem', { name: m.presets_edit() }))
    const dialog = await screen.findByRole('dialog', { name: m.presets_edit_title() })
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))

    expect(await screen.findByText(m.error_preset_not_found())).toBeTruthy()
    expect(screen.getByRole('dialog', { name: m.presets_edit_title() })).toBeTruthy()
  })

  it('go along when their group is renamed or deleted', async () => {
    const { calls, user, section } = await openPresets(STORED, {
      'POST /api/presets/move': () => empty(),
      'POST /api/presets/delete': () => empty(),
    })
    const menu = () =>
      user.click(within(section).getByRole('button', { name: m.presets_group_menu({ name: 'Travel' }) }))
    await menu()
    await user.click(await screen.findByRole('menuitem', { name: m.presets_group_rename() }))
    const dialog = await screen.findByRole('dialog', { name: m.presets_group_rename_title() })
    await user.type(within(dialog).getByRole('textbox', { name: m.name() }), 's{Enter}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(sent(calls, 'POST', '/api/presets/move')).toEqual([{ presetIds: ['2', '1'], group: 'Travels' }])

    await menu()
    await user.click(await screen.findByRole('menuitem', { name: m.presets_group_delete() }))
    const question = await screen.findByRole('alertdialog')
    expect(within(question).getByText(m.presets_delete_group_text({ count: 2, shown: '2' }))).toBeTruthy()
    expect(sent(calls, 'POST', '/api/presets/delete')).toEqual([])
    await user.click(within(question).getByRole('button', { name: m.presets_delete_confirm() }))
    expect(await screen.findByText(m.presets_deleted())).toBeTruthy()
    expect(sent(calls, 'POST', '/api/presets/delete')).toEqual([{ presetIds: ['2', '1'] }])
  })

  it('can be loaded again when that failed', async () => {
    const { section } = await openPresets([], { 'GET /api/presets': () => apiError(500, 'internal') })
    expect(await within(section).findByRole('button', { name: m.error_retry() })).toBeTruthy()
  })
})

describe('importing presets', () => {
  const pick = (section: HTMLElement, files: File[]) => {
    const input = section.querySelector('input[type="file"]')
    if (!(input instanceof HTMLInputElement)) throw new Error('no picker')
    fireEvent.change(input, { target: { files } })
  }

  it('sends one file after the other and says what came of each', async () => {
    const answers: Record<string, PresetImport> = {
      'S%C3%BCd.zip': {
        presets: [preset('9', 'South', 'Trips'), preset('8', 'North', 'Trips', { notes: [{ kind: 'clarity' }] })],
        existing: 1,
        updated: 2,
        ignored: 3,
        failed: [{ file: 'Camera.dcp', reason: 'profile', notes: [] }],
      },
      'curves.xmp': {
        presets: [],
        existing: 0,
        updated: 0,
        ignored: 0,
        failed: [{ file: 'curves.xmp', reason: 'nothingUsable', notes: [{ kind: 'masks' }] }],
      },
    }
    const names: string[] = []
    const { user, section } = await openPresets([])
    expect(within(section).getByText(m.presets_empty())).toBeTruthy()
    const usual = globalThis.fetch
    vi.stubGlobal('fetch', async (input: string, init?: RequestInit) => {
      if (!input.startsWith('/api/presets/import')) return usual(input, init)
      expect(input).toBe('/api/presets/import?language=en')
      const name = new Headers(init?.headers).get('Elea-Filename') ?? ''
      names.push(name)
      expect(init?.body).toBeInstanceOf(File)
      return name in answers ? json(200, answers[name]) : apiError(500, 'internal')
    })
    const large = new File(['x'], 'large.dng')
    vi.spyOn(large, 'size', 'get').mockReturnValue(64 * 1024 * 1024 + 1)

    pick(section, [new File(['x'], 'Süd.zip'), large, new File(['x'], 'broken.cube'), new File(['x'], 'curves.xmp')])

    const dialog = await screen.findByRole('dialog', { name: m.presets_result_title() })
    expect(names).toEqual(['S%C3%BCd.zip', 'broken.cube', 'curves.xmp'])
    expect(within(dialog).getByText(m.presets_result_new({ count: 2, shown: '2' }))).toBeTruthy()
    expect(within(dialog).getByText(m.presets_result_updated({ count: 2, shown: '2' }))).toBeTruthy()
    expect(within(dialog).getByText(m.presets_result_existing({ count: 1, shown: '1' }))).toBeTruthy()
    expect(within(dialog).getByText(m.presets_result_ignored({ count: 3, shown: '3' }))).toBeTruthy()
    const lines = within(dialog)
      .getAllByRole('listitem')
      .map((item) => item.textContent)
    expect(lines).toEqual([
      `Camera.dcp${m.preset_failure_profile()}`,
      `large.dng${m.preset_failure_too_large()}`,
      `broken.cube${m.error_internal()}`,
      `curves.xmp${m.preset_failure_only({ notes: m.preset_note_masks() })}`,
      `North${m.preset_left_out({ notes: m.preset_note_clarity() })}`,
    ])
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('opens the picker from the icon and from the word in the empty list, but not twice', async () => {
    let answer: (response: Response) => void = () => {}
    const { user, section } = await openPresets([], {
      'POST /api/presets/import': () => new Promise<Response>((resolve) => (answer = resolve)),
    })
    const opened = vi.spyOn(HTMLInputElement.prototype, 'click').mockImplementation(() => {})
    const word = within(section).getByText(m.presets_import())
    const buttons = within(section).getAllByRole('button', { name: m.presets_import() })
    expect(buttons).toContain(word)
    expect(buttons).toHaveLength(2)
    for (const button of buttons) await user.click(button)
    expect(opened).toHaveBeenCalledTimes(2)

    pick(section, [new File(['x'], 'a.xmp'), new File(['x'], 'b.xmp')])
    expect(await within(section).findByText(m.presets_importing({ done: '1', total: '2' }))).toBeTruthy()
    expect(buttons.map((button) => button.hasAttribute('disabled'))).toEqual([true, true])
    answer(json(200, { presets: [], existing: 0, updated: 0, ignored: 0, failed: [] }))
    expect(await within(section).findByText(m.presets_importing({ done: '2', total: '2' }))).toBeTruthy()
    answer(json(200, { presets: [], existing: 0, updated: 0, ignored: 0, failed: [] }))
    expect(await screen.findByText(m.presets_result_none())).toBeTruthy()
  })

  it('says when nothing was found', async () => {
    const { section } = await openPresets([], {
      'POST /api/presets/import': () => json(200, { presets: [], existing: 0, updated: 0, ignored: 0, failed: [] }),
    })
    pick(section, [new File(['x'], 'empty.zip')])
    expect(await screen.findByText(m.presets_result_none())).toBeTruthy()
  })
})
