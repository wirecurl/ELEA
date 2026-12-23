import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, AssetEdit, PhotoEdit } from '@/lib/api/schema.gen'
import { formatBytes } from '@/lib/format'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandOf, commandsIn, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { withWindowLayout } from '@/test/layout'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'
import { withMotionTokens } from '@/test/tokens'

let restoreWidth: () => void
let restoreTokens: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  restoreTokens = withMotionTokens()
  withWindowLayout()
  // The preview of a photo of 3000 × 2000 pixels, which happy-dom does not load.
  vi.spyOn(HTMLImageElement.prototype, 'naturalWidth', 'get').mockReturnValue(2048)
  vi.spyOn(HTMLImageElement.prototype, 'naturalHeight', 'get').mockReturnValue(1365)
})

afterEach(() => {
  vi.restoreAllMocks()
  restoreWidth()
  restoreTokens()
  vi.unstubAllGlobals()
})

const photo = entry('a', '2024-06', 20, { thumbhash: 'AAAA' })
const film = entry('v', '2024-06', 10, { kind: 'video' })
const turned: PhotoEdit = { ...UNEDITED, quarterTurns: 1 }
const rendering = { id: 'a-edited', width: 2000, height: 3000, size: 1_234_000 }
const edited = (extra: Partial<AssetEdit> = {}): AssetEdit => ({
  settings: turned,
  state: 'ready',
  rendering,
  ...extra,
})

function api(edit: AssetEdit | null = null, overrides: Parameters<typeof mockApi>[0] = {}, extra: Partial<Asset> = {}) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 2)]),
    'GET /api/timeline?scope=all&month=2024-06': () => json(200, [photo, film]),
    'GET /api/assets/a': () => json(200, detail(photo, { edit, ...extra })),
    'GET /api/assets/v': () => json(200, detail(film)),
    'POST /api/commands': applied,
    ...overrides,
  })
}

type User = ReturnType<typeof renderApp>['user']

const viewer = async () => {
  const dialog = await screen.findByRole('dialog')
  await within(dialog).findByRole('button', { name: m.action_edit() })
  return dialog
}
const findEditor = () => screen.findByRole('dialog', { name: m.edit_title() })

/** Opens the editor over the viewer and loads the preview it draws. */
async function openEditor(user: User) {
  await viewer()
  await user.keyboard('e')
  const editor = await findEditor()
  const image = editor.querySelector('img')
  if (!image) throw new Error('no preview')
  expect(image.getAttribute('src')).toBe('/api/assets/a/preview?unedited=true')
  await within(editor).findByRole('button', { name: m.ui_save() })
  await waitFor(() => {
    fireEvent.load(image)
    expect(within(editor).getByRole('status').textContent).not.toBe('')
  })
  return editor
}

const pixels = (editor: HTMLElement) => within(editor).getByRole('status').textContent
const save = (user: User, editor: HTMLElement) => user.click(within(editor).getByRole('button', { name: m.ui_save() }))
const pressed = (editor: HTMLElement, name: string) =>
  within(editor).getByRole('button', { name }).getAttribute('aria-pressed')

describe('the photo editor', () => {
  it('turns, mirrors, straightens and crops by keyboard, and saves what it shows', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))

    await user.keyboard('rm')
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
    within(editor).getByRole('slider', { name: m.edit_side_left() }).focus()
    await user.keyboard('{Shift>}{ArrowRight}{/Shift}{ArrowRight}')
    expect(pixels(editor)).toBe(m.info_pixels({ width: 1780, height: 3000 }))
    within(editor).getByRole('slider', { name: m.edit_side_bottom() }).focus()
    await user.keyboard('{Shift>}{ArrowUp}{/Shift}')
    within(editor).getByRole('slider', { name: m.edit_crop() }).focus()
    await user.keyboard('{ArrowDown}{ArrowDown}{ArrowLeft}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    expect(command).toMatchObject({ assetId: 'a', edit: { mirrored: true, straighten: 0 } })
    // Mirrored after the turn, which is a turn the other way of the mirrored file.
    expect(command.edit.quarterTurns).toBe(3)
    const { left, top, width, height } = command.edit.crop
    expect([left, top, width, height].map((part) => part.toFixed(4))).toEqual(['0.1000', '0.0200', '0.8900', '0.9000'])
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    expect(await screen.findByText(m.edit_saved())).toBeTruthy()
  })

  it('takes a saved edit back with one command', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.keyboard('r')
    await save(user, editor)

    await user.click(await screen.findByRole('button', { name: m.action_undo() }))

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    const set = calls.find((call) => call.path === '/api/commands')
    expect(commandsIn(calls)[1]).toEqual({ type: 'undoPhotoEdit', commandId: commandOf(set).id })
    // The keys are the viewer's again.
    await user.keyboard('r')
    await waitFor(() => expect(commandsIn(calls)[2]).toEqual({ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 1 }))
  })

  it('straightens to the number typed, within its limits', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const number = within(editor).getByRole('textbox', { name: m.edit_straighten() })

    await user.clear(number)
    await user.type(number, '-7.5{Enter}')
    // The letters typed into the field are not shortcuts.
    await user.type(number, 'r{Tab}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({ edit: { mirrored: false, quarterTurns: 0, straighten: -7.5 } })
  })

  it('crops to a ratio, upright or across', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    expect(pressed(editor, m.edit_ratio_free())).toBe('true')
    expect(within(editor).getByRole('button', { name: m.edit_upright() }).hasAttribute('disabled')).toBe(true)

    await user.click(within(editor).getByRole('button', { name: '4:3' }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2667, height: 2000 }))
    expect(pressed(editor, m.edit_across())).toBe('true')

    await user.click(within(editor).getByRole('button', { name: m.edit_upright() }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 1500, height: 2000 }))

    await user.click(within(editor).getByRole('button', { name: m.edit_ratio_square() }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 2000 }))

    await user.click(within(editor).getByRole('button', { name: m.edit_ratio_free() }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
  })

  it('does not offer ratios the photo is too small for', async () => {
    api(null, {}, { width: 100, height: 80, resources: [] })
    const { user } = renderApp('/photos/a')
    vi.spyOn(HTMLImageElement.prototype, 'naturalWidth', 'get').mockReturnValue(100)
    vi.spyOn(HTMLImageElement.prototype, 'naturalHeight', 'get').mockReturnValue(80)
    const editor = await openEditor(user)

    expect(within(editor).getByRole('button', { name: '16:9' }).hasAttribute('disabled')).toBe(true)
    expect(within(editor).getByRole('button', { name: '4:3' }).hasAttribute('disabled')).toBe(false)
  })

  it('drags sides and corners with the pointer, and gives back what was lost at an edge', async () => {
    api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const crop = within(editor).getByRole('slider', { name: m.edit_crop() })
    const right = within(editor).getByRole('slider', { name: m.edit_side_right() })
    // A photo of 3000 × 2000 pixels in 1000 × 800 less the margins.
    const scale = (1000 - 56) / 3000

    fireEvent.pointerDown(right, { pointerId: 1, button: 0, clientX: 900, clientY: 300 })
    fireEvent.pointerMove(right, { pointerId: 2, clientX: 0, clientY: 300 })
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    fireEvent.pointerMove(right, { pointerId: 1, clientX: 900 - 1000 * scale, clientY: 300 })
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 2000 }))
    fireEvent.pointerMove(right, { pointerId: 1, clientX: 900 + 500 * scale, clientY: 300 })
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    fireEvent.pointerMove(right, { pointerId: 1, clientX: 900 - 1500 * scale, clientY: 300 })
    fireEvent.lostPointerCapture(right, { pointerId: 1 })
    fireEvent.pointerMove(right, { pointerId: 1, clientX: 900, clientY: 300 })
    expect(pixels(editor)).toBe(m.info_pixels({ width: 1500, height: 2000 }))

    fireEvent.pointerDown(crop, { pointerId: 3, button: 0, clientX: 100, clientY: 100 })
    fireEvent.pointerMove(crop, { pointerId: 3, clientX: 900, clientY: 100 })
    expect(crop.getAttribute('aria-valuetext')).toBe(m.edit_crop_position({ left: 50, top: 0 }))
  })

  it('starts from the saved edit, and saves nothing when it stays', async () => {
    const calls = api(edited())
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))

    await user.keyboard('rrrr')
    await save(user, editor)

    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    expect(commandsIn(calls)).toEqual([])
  })

  it('saves an edit again that could not be drawn', async () => {
    const calls = api(edited({ state: 'failed', rendering: null }))
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)

    await save(user, editor)

    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'setPhotoEdit', assetId: 'a', edit: turned, steps: [{ edit: turned }] },
      ]),
    )
  })

  it('puts everything back with reset, and asks before changes are lost', async () => {
    const calls = api(edited())
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)

    await user.click(within(editor).getByRole('button', { name: m.edit_reset() }))
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    const cancel = () => user.click(within(editor).getByRole('button', { name: m.ui_cancel() }))
    await cancel()
    const question = await screen.findByRole('alertdialog', { name: m.edit_discard_title() })
    await user.click(within(question).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    await cancel()
    await user.click(await screen.findByRole('button', { name: m.edit_discard() }))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    expect(commandsIn(calls)).toEqual([])

    const again = await openEditor(user)
    expect(pixels(again)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
    await user.click(within(again).getByRole('button', { name: m.edit_reset() }))
    await save(user, again)
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'setPhotoEdit', assetId: 'a', edit: UNEDITED, steps: [{ edit: UNEDITED }] },
      ]),
    )
    expect(await screen.findByText(m.edit_reset_done())).toBeTruthy()
  })

  it('changes light and colour with sliders and numbers, step by step', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const { findByRole, getByRole } = within(editor)
    await user.click(getByRole('tab', { name: m.edit_light() }))
    // Several presses in a row are one step.
    ;(await findByRole('slider', { name: m.edit_contrast() })).focus()
    await user.keyboard('{ArrowRight}{ArrowRight}{Shift>}{ArrowRight}{/Shift}')
    const exposure = getByRole('textbox', { name: m.edit_exposure() })
    await user.clear(exposure)
    await user.type(exposure, '0.35{Enter}')
    expect(getByRole('slider', { name: m.edit_exposure() }).getAttribute('aria-valuenow')).toBe('0.35')

    await user.click(getByRole('tab', { name: m.edit_colour() }))
    await user.click(await findByRole('button', { name: m.edit_ranges() }))
    await user.click(await findByRole('button', { name: m.edit_range_blue() }))
    getByRole('slider', { name: m.edit_luminance() }).focus()
    await user.keyboard('{Shift>}{ArrowLeft}{/Shift}')
    await user.click(getByRole('tab', { name: m.edit_light() }))
    // Back to neutral, which is not saved.
    ;(await findByRole('slider', { name: m.edit_contrast() })).focus()
    await user.keyboard('{Delete}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    const blue = { ranges: { blue: { luminance: -10 } } }
    expect(command.steps?.map(({ edit }) => edit.adjustments)).toEqual([
      { contrast: 12 },
      { contrast: 12, exposure: 0.35 },
      { contrast: 12, exposure: 0.35, ...blue },
      { exposure: 0.35, ...blue },
    ])
    expect(command.edit).toEqual({ ...UNEDITED, adjustments: { exposure: 0.35, ...blue } })
  })

  it('goes back and forth between the steps', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const undo = within(editor).getByRole('button', { name: m.edit_undo() })
    const redo = within(editor).getByRole('button', { name: m.edit_redo() })
    expect([undo.getAttribute('aria-disabled'), redo.getAttribute('aria-disabled')]).toEqual(['true', 'true'])

    await user.keyboard('rrr{Control>}zz{/Control}')
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
    await user.click(redo)
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    await user.click(undo)
    await user.keyboard('m')
    expect(redo.getAttribute('aria-disabled')).toBe('true')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    const turns = command.steps?.map(({ edit }) => [edit.quarterTurns, edit.mirrored])
    // What was undone stays among the steps, and so does the way back.
    expect(turns).toEqual([
      [1, false],
      [2, false],
      [3, false],
      [1, false],
      [3, true],
    ])
  })

  it('bends the tone curve by keyboard', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const { findByRole, getByRole } = within(editor)
    await user.click(getByRole('tab', { name: m.edit_light() }))
    await user.click(await findByRole('button', { name: m.edit_curve() }))
    await user.click(await findByRole('button', { name: m.edit_curve_red() }))
    await user.click(getByRole('button', { name: m.edit_curve_add() }))
    act(() => getByRole('slider', { name: m.edit_curve_point({ number: 2 }) }).focus())
    await user.keyboard('{Shift>}{ArrowUp}{/Shift}{ArrowLeft}')
    act(() => getByRole('slider', { name: m.edit_curve_point({ number: 1 }) }).focus())
    // The first point is one of the ends and stays, but may rise.
    await user.keyboard('{Delete}{ArrowUp}')
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({
      edit: {
        adjustments: {
          curves: {
            red: [
              { x: 0, y: 1 },
              { x: 127, y: 138 },
              { x: 255, y: 255 },
            ],
          },
        },
      },
    })
  })

  it('says when the look of a photo cannot be drawn', async () => {
    const look = { name: 'Bought', lut: '0'.repeat(64), strength: 100 }
    api(edited({ settings: { ...UNEDITED, adjustments: { look } } }))
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('e')
    const editor = await findEditor()
    fireEvent.load(editor.querySelector('img') ?? editor)

    expect(await within(editor).findByText(m.edit_look_missing())).toBeTruthy()
  })

  it('stays open with the changes when saving fails', async () => {
    api(null, { 'POST /api/commands': () => apiError(400, 'invalid_edit') })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.keyboard('r')

    await save(user, editor)

    expect(await screen.findByText(m.error_invalid_edit())).toBeTruthy()
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
  })

  it('says when there is no preview to edit', async () => {
    api()
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('e')
    const editor = await findEditor()
    fireEvent.error(editor.querySelector('img') ?? editor)

    expect(await within(editor).findByText(m.viewer_preview_unavailable())).toBeTruthy()
    expect(within(editor).getByRole('button', { name: m.ui_save() }).hasAttribute('disabled')).toBe(true)
  })

  it('shows the original for as long as the button is held', async () => {
    api(edited())
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const compare = within(editor).getByRole('button', { name: m.edit_compare() })
    const crop = () => within(editor).queryByRole('slider', { name: m.edit_crop() })

    await user.pointer({ keys: '[MouseLeft>]', target: compare })
    expect(crop()).toBeNull()
    await user.pointer({ keys: '[/MouseLeft]', target: compare })
    expect(crop()).toBeTruthy()

    compare.focus()
    await user.keyboard('{ >}')
    expect(crop()).toBeNull()
    await user.keyboard('{/ }')
    expect(crop()).toBeTruthy()
    // A screen reader clicks without pressing.
    act(() => compare.click())
    expect(crop()).toBeNull()
    act(() => compare.click())
    expect(crop()).toBeTruthy()
  })
})

describe('an edited photo in the viewer', () => {
  it('offers the edited picture and the originals to download, each by its name', async () => {
    api(edited())
    const { user } = renderApp('/photos/a')
    await user.click(within(await viewer()).getByRole('button', { name: m.viewer_download_menu() }))

    const menu = await screen.findByRole('menu')
    expect(within(menu).getByText(m.viewer_download_originals())).toBeTruthy()
    const targets = within(menu)
      .getAllByRole('menuitem')
      .map((item) => [item.textContent, item.getAttribute('href')])
    expect(targets).toEqual([
      [m.viewer_download_edited(), '/api/assets/a/resources/a-edited/original'],
      ['a.jpg', '/api/assets/a/resources/a-r/original'],
    ])
  })

  it('shows the photo without its edit while its badge is held', async () => {
    api(edited())
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()
    const badge = within(dialog).getByRole('button', { name: `${m.viewer_edited()}: ${m.edit_compare()}` })
    const original = () => dialog.querySelector('img[src="/api/assets/a/preview?unedited=true"]')

    await user.pointer({ keys: '[MouseLeft>]', target: badge })
    expect(original()).toBeTruthy()
    await user.pointer({ keys: '[/MouseLeft]', target: badge })
    expect(original()).toBeNull()
  })

  it.each([
    ['pending', m.viewer_edit_pending(), m.info_edit_pending()],
    ['failed', m.viewer_edit_failed(), m.info_edit_failed()],
  ] as const)('says that an edit is %s', async (state, badge, text) => {
    api(edited({ state, rendering: null }))
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()

    expect(within(dialog).getByText(badge)).toBeTruthy()
    await user.keyboard('i')
    expect(await screen.findByText(text)).toBeTruthy()
    // Nothing is drawn yet, so there is only the original to download.
    expect(within(dialog).getByRole('link', { name: m.viewer_download() }).getAttribute('href')).toBe(
      '/api/assets/a/resources/a-r/original',
    )
  })

  it('goes back to the original from its details, and leaves the keys to the viewer', async () => {
    let edit: AssetEdit | null = edited()
    const calls = api(null, {
      'GET /api/assets/a': () => json(200, detail(photo, { edit })),
      'POST /api/commands': (call) => {
        edit = null
        return applied(call)
      },
    })
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('i')
    expect(await screen.findByText(m.info_edit_ready())).toBeTruthy()
    const size = [formatBytes(rendering.size), m.info_pixels({ width: 2000, height: 3000 })].join(' · ')
    expect(screen.getByText(size)).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.info_edit_reset() }))

    await waitFor(() => expect(screen.queryByText(m.info_edit_ready())).toBeNull())
    expect(commandsIn(calls)).toEqual([{ type: 'resetPhotoEdit', assetIds: ['a'] }])
    await user.keyboard('{Shift>}R{/Shift}')
    await waitFor(() => expect(commandsIn(calls)[1]).toEqual({ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 3 }))
  })

  it('leaves videos as they are', async () => {
    const calls = api(null, { 'GET /api/assets/v/video?codecs=': () => empty() })
    const { user } = renderApp('/photos/v')
    const dialog = await screen.findByRole('dialog')
    await within(dialog).findByRole('button', { name: m.action_trash() })

    await user.keyboard('er')

    expect(within(dialog).queryByRole('button', { name: m.action_edit() })).toBeNull()
    expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull()
    expect(commandsIn(calls)).toEqual([])
  })
})

describe('turning photos of the grid', () => {
  const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? document.body
  const select = (user: User, id: string) =>
    user.click(within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  const ready = async () => {
    const rendered = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
    return rendered
  }

  it('turns the photos of a selection and leaves its videos out', async () => {
    const calls = api()
    const { user } = await ready()
    await select(user, 'a')
    await select(user, 'v')
    const bar = await screen.findByRole('toolbar', { name: m.selection_label() })

    await user.click(within(bar).getByRole('button', { name: m.action_turn_left() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 3 }]))
    expect(await screen.findByText(m.edit_turned({ count: 1, shown: '1' }))).toBeTruthy()

    await user.keyboard('r')
    await waitFor(() => expect(commandsIn(calls)[1]).toEqual({ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 1 }))
  })

  it('says that videos are not turned when there is nothing else', async () => {
    const calls = api()
    const { user } = await ready()
    await select(user, 'v')
    const bar = await screen.findByRole('toolbar', { name: m.selection_label() })
    const turn = within(bar).getByRole('button', { name: m.action_turn_right() })

    expect(turn.getAttribute('aria-disabled')).toBe('true')
    expect(turn.getAttribute('aria-description')).toBe(m.turn_only_photos())
    await user.keyboard('r')
    expect(commandsIn(calls)).toEqual([])
  })

  it('edits and turns from the menu of a photo, which a video lacks', async () => {
    const calls = api()
    const { user } = await ready()
    await user.pointer({ keys: '[MouseRight]', target: tile('a') })
    await user.click(await screen.findByRole('menuitem', { name: m.action_turn_right() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'turnPhotos', assetIds: ['a'], quarterTurns: 1 }]))

    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.pointer({ keys: '[MouseRight]', target: tile('v') })
    const menu = await screen.findByRole('menu')
    expect(within(menu).queryByRole('menuitem', { name: m.action_edit() })).toBeNull()
    expect(within(menu).queryByRole('menuitem', { name: m.action_turn_left() })).toBeNull()
    await user.keyboard('{Escape}')

    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.pointer({ keys: '[MouseRight]', target: tile('a') })
    await user.click(await screen.findByRole('menuitem', { name: m.action_edit() }))
    expect(await findEditor()).toBeTruthy()
  })
})
