import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { drawEdit } from '@/components/photo-edit/draw-edit'
import type { AssetEdit, Command, PhotoVersion } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandOf, commandsIn, empty, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, editorEnvironment, photo, type User, viewer } from '@/test/photo-editor'
import { detail, personal } from '@/test/timeline'

vi.mock('@/components/photo-edit/draw-edit', () => ({ drawEdit: vi.fn() }))

editorEnvironment()

let addresses = 0
beforeEach(() => {
  addresses = 0
  vi.spyOn(URL, 'createObjectURL').mockImplementation(() => `blob:drawn-${++addresses}`)
  vi.spyOn(URL, 'revokeObjectURL').mockReturnValue(undefined)
  vi.mocked(drawEdit)
    .mockReset()
    .mockImplementation(async () => ({ picture: new Blob(['jpeg'], { type: 'image/jpeg' }), aspect: 1.5 }))
})

const contrast = (value: number) => ({ ...UNEDITED, adjustments: { contrast: value } })
const print: PhotoVersion = { name: 'Print', edit: contrast(20) }
const wall: PhotoVersion = { name: 'Wall', edit: { ...UNEDITED, mirrored: true } }
const shown = (settings: AssetEdit['settings']): AssetEdit => ({ settings, state: 'ready', rendering: null })

interface Photo {
  edit: AssetEdit | null
  versions?: PhotoVersion[]
}

/** What the server has of a photo after a command, as far as these tests send some. */
function after(command: Command, { edit, versions = [] }: Photo): Photo {
  switch (command.type) {
    case 'setPhotoEdit':
      return { edit: shown(command.edit), versions }
    case 'resetPhotoEdit':
      return { edit: null, versions }
    case 'keepPhotoVersion':
      return { edit, versions: [...versions, { name: command.name, edit: command.edit }] }
    case 'renamePhotoVersion':
      return {
        edit,
        versions: versions.map((version) =>
          version.name === command.from ? { ...version, name: command.to } : version,
        ),
      }
    case 'dropPhotoVersion':
      return { edit, versions: versions.filter(({ name }) => name !== command.name) }
    default:
      throw new Error(`not for these tests: ${command.type}`)
  }
}

async function open(photoNow: Photo, overrides: Parameters<typeof api>[1] = {}) {
  let now = photoNow
  let before = now
  const calls = api(null, {
    'GET /api/assets/a': () => json(200, detail(photo, now)),
    'GET /api/assets/a/preview': () => empty(),
    'POST /api/commands': (call) => {
      const { command } = commandOf(call)
      const next = command.type === 'undoPhotoEdit' ? { ...now, edit: before.edit } : after(command, now)
      before = now
      now = next
      return applied(call)
    },
    ...overrides,
  })
  const { user } = renderApp('/photos/a')
  return { user, calls, dialog: await viewer() }
}

const strip = () => screen.findByRole('region', { name: m.versions() })
const tiles = (part: HTMLElement) =>
  within(within(part).getByRole('group', { name: m.versions() }))
    .getAllByRole('button')
    .map((tile) => tile.getAttribute('aria-label'))
const tile = (part: HTMLElement, name: string) => within(part).getByRole('button', { name })
const everywhere = (name: string) => m.versions_current({ name })
const pictures = (part: Element) => [...part.querySelectorAll('img')].map((image) => image.getAttribute('src'))
const button = (part: HTMLElement) => within(part).queryByRole('button', { name: m.versions_show() })

/** The part of the menu with the ways to look at the photo. */
async function viewMenu(user: User, dialog: HTMLElement) {
  await user.click(within(dialog).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name: m.menu_view() }))
  await waitFor(() => expect(screen.getAllByRole('menu')).toHaveLength(2))
  return screen.getAllByRole('menu')[1] ?? document.body
}
async function inMenuOf(user: User, element: HTMLElement, name: string) {
  fireEvent.contextMenu(element)
  await user.click(await screen.findByRole('menuitem', { name }))
}

describe('the versions in the viewer', () => {
  it('open from the menu with what shows everywhere', async () => {
    const { user, dialog, calls } = await open({ edit: shown(print.edit), versions: [print, wall] })
    const entry = within(await viewMenu(user, dialog)).getByRole('menuitem', { name: m.versions() })
    act(() => entry.focus())
    await user.keyboard('{Enter}')

    const part = await strip()
    expect(tiles(part)).toEqual([everywhere('Print'), 'Wall', m.history_original()])
    expect(tile(part, everywhere('Print')).getAttribute('aria-pressed')).toBe('true')
    // There is nothing to choose, and what is shown has a name.
    expect(button(part)).toBeNull()
    expect(within(part).queryByRole('button', { name: m.version_keep() })).toBeNull()
    expect(within(part).queryByText(m.versions_shared())).toBeNull()
    expect(drawEdit).not.toHaveBeenCalled()
    expect(commandsIn(calls)).toEqual([])
  })

  it.each<[string, Photo, number, boolean]>([
    ['a photo as it came', { edit: null }, 9, false],
    ['an edited one on a server that keeps none', { edit: shown(print.edit) }, 8, false],
    ['an edited one', { edit: shown(print.edit) }, 9, true],
    ['one that shows its original again', { edit: null, versions: [print] }, 9, true],
  ])('are offered where there are any: %s', async (_, photoNow, editing, isOffered) => {
    const { user, dialog } = await open(photoNow, {
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing }),
    })
    const menu = await viewMenu(user, dialog)
    expect(within(menu).queryByRole('menuitem', { name: m.versions() }) !== null).toBe(isOffered)
    await user.keyboard('{Escape}{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.keyboard('{Shift>}V{/Shift}')
    expect(screen.queryByRole('region', { name: m.versions() }) !== null).toBe(isOffered)
  })

  it('show one here alone until it is chosen', async () => {
    const { user, dialog, calls } = await open({ edit: shown(print.edit), versions: [print, wall] })
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    await user.click(tile(part, 'Wall'))

    await waitFor(() => expect(pictures(dialog)).toContain('blob:drawn-1'))
    expect(vi.mocked(drawEdit).mock.calls[0]?.[1]).toEqual(wall.edit)
    expect(
      within(dialog)
        .getAllByRole('status')
        .map((status) => status.textContent),
    ).toContain('Wall')
    expect(commandsIn(calls)).toEqual([])

    // Back and forth, it is not drawn again.
    await user.click(tile(part, everywhere('Print')))
    await waitFor(() => expect(pictures(dialog)).not.toContain('blob:drawn-1'))
    await user.click(tile(part, 'Wall'))
    await waitFor(() => expect(pictures(dialog)).toContain('blob:drawn-1'))
    expect(drawEdit).toHaveBeenCalledOnce()

    await user.click(tile(part, 'Wall'))
    const choice = button(part)
    if (!choice) throw new Error('nothing to choose with')
    await user.click(choice)
    expect(await screen.findByText(m.version_shown({ name: 'Wall' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([
      {
        type: 'setPhotoEdit',
        assetId: 'a',
        edit: { ...wall.edit, perspective: {}, masks: [], retouch: [], eyes: [] },
      },
    ])
    await waitFor(() => expect(tiles(part)).toEqual(['Print', everywhere('Wall'), m.history_original()]))
    expect(button(part)).toBeNull()
    expect(document.activeElement).toBe(tile(part, everywhere('Wall')))
  })

  it('go back to the original as one of them', async () => {
    const { user, dialog, calls } = await open({ edit: shown(print.edit), versions: [print] })
    expect(within(dialog).getByText(m.viewer_edited())).toBeTruthy()
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    await user.click(tile(part, m.history_original()))
    await waitFor(() => expect(within(dialog).queryByText(m.viewer_edited())).toBeNull())
    await user.click(within(part).getByRole('button', { name: m.versions_show() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'resetPhotoEdit', assetIds: ['a'] }]))
  })

  it('go with the arrows, which do not leave the photo', async () => {
    const { user } = await open({ edit: shown(print.edit), versions: [print, wall] })
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    await waitFor(() => expect(document.activeElement).toBe(tile(part, everywhere('Print'))))
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(tile(part, 'Wall').getAttribute('aria-pressed')).toBe('true'))
    expect(document.activeElement).toBe(tile(part, 'Wall'))
    expect(await strip()).toBe(part)
  })

  it('close with Escape before the viewer does, without a change', async () => {
    const { user, dialog, calls } = await open({ edit: shown(print.edit), versions: [print, wall] })
    await user.keyboard('{Shift>}V{/Shift}')
    await user.click(tile(await strip(), 'Wall'))
    await waitFor(() => expect(pictures(dialog)).toContain('blob:drawn-1'))
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('region', { name: m.versions() })).toBeNull())
    expect(await viewer()).toBe(dialog)
    expect(pictures(dialog)).not.toContain('blob:drawn-1')
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:drawn-1')
    expect(commandsIn(calls)).toEqual([])
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('say when one cannot be drawn, and draw it when asked again', async () => {
    vi.mocked(drawEdit).mockRejectedValueOnce(new Error('no context'))
    const { user, dialog } = await open({ edit: shown(print.edit), versions: [print, wall] })
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    await user.click(tile(part, 'Wall'))
    expect(await within(dialog).findByText(m.versions_unshowable())).toBeTruthy()
    await user.click(tile(part, everywhere('Print')))
    await user.click(tile(part, 'Wall'))
    await waitFor(() => expect(pictures(dialog)).toContain('blob:drawn-1'))
    expect(within(dialog).queryByText(m.versions_unshowable())).toBeNull()
  })

  it('go back to what the photo shows once that is something else', async () => {
    const { user, dialog, calls } = await open({ edit: shown(print.edit), versions: [print, wall] })
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    await user.click(tile(part, 'Wall'))
    // A new name for what it shows changes nothing of that.
    await inMenuOf(user, tile(part, everywhere('Print')), m.version_rename())
    const ask = await screen.findByRole('dialog', { name: m.version_rename_title() })
    await user.type(within(ask).getByRole('textbox', { name: m.name() }), 'er{Enter}')
    await waitFor(() => expect(tiles(part)).toContain(everywhere('Printer')))
    expect(tile(part, 'Wall').getAttribute('aria-pressed')).toBe('true')

    await user.click(within(part).getByRole('button', { name: m.versions_show() }))
    await waitFor(() => expect(tile(part, everywhere('Wall')).getAttribute('aria-pressed')).toBe('true'))
    await user.click(await screen.findByRole('button', { name: m.action_undo() }))
    await waitFor(() => expect(tile(part, everywhere('Printer')).getAttribute('aria-pressed')).toBe('true'))
    expect(button(part)).toBeNull()
    expect(pictures(dialog)).not.toContain('blob:drawn-1')
    expect(commandsIn(calls)).toHaveLength(3)
  })

  it('stay with what is looked at when choosing fails', async () => {
    const { user } = await open(
      { edit: shown(print.edit), versions: [print, wall] },
      { 'POST /api/commands': () => apiError(400, 'invalid_request') },
    )
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    await user.click(tile(part, 'Wall'))
    await user.click(within(part).getByRole('button', { name: m.versions_show() }))
    await waitFor(() => expect(button(part)?.hasAttribute('disabled')).toBe(false))
    expect(tiles(part)).toEqual([everywhere('Print'), 'Wall', m.history_original()])
    expect(tile(part, 'Wall').getAttribute('aria-pressed')).toBe('true')
  })

  it('say that a choice is for everyone in the shared library', async () => {
    const { user } = await open(
      { edit: shown(print.edit), versions: [print] },
      { 'GET /api/libraries': () => json(200, [{ ...personal, kind: 'shared' }]) },
    )
    await user.keyboard('{Shift>}V{/Shift}')
    expect(within(await strip()).getByText(m.versions_shared())).toBeTruthy()
  })

  it('take what is shown now among them', async () => {
    const { user, calls } = await open({ edit: shown(contrast(5)), versions: [print] })
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    expect(tiles(part)).toEqual([m.versions_now(), 'Print', m.history_original()])
    await user.click(within(part).getByRole('button', { name: m.version_keep() }))
    const ask = await screen.findByRole('dialog', { name: m.version_keep() })
    const field = within(ask).getByRole('textbox', { name: m.name() })
    expect(field).toHaveProperty('value', 'Version 1')
    await user.clear(field)
    await user.type(field, ' Print ')
    // The name would go from one to the other, which is said before.
    expect(within(ask).getByText(m.version_moves({ name: 'Print' }))).toBeTruthy()
    await user.clear(field)
    await user.type(field, 'Pale')
    expect(within(ask).queryByText(m.version_moves({ name: 'Print' }))).toBeNull()
    await user.keyboard('{Enter}')

    expect(await screen.findByText(m.version_kept({ name: 'Pale' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'keepPhotoVersion', assetId: 'a', name: 'Pale', edit: contrast(5) }])
    await waitFor(() => expect(tiles(part)).toEqual(['Print', everywhere('Pale'), m.history_original()]))
    expect(within(part).queryByRole('button', { name: m.version_keep() })).toBeNull()
  })

  it('are given other names, none of them twice', async () => {
    const { user, calls } = await open({ edit: shown(print.edit), versions: [print, wall] })
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    await inMenuOf(user, tile(part, 'Wall'), m.version_rename())
    const ask = await screen.findByRole('dialog', { name: m.version_rename_title() })
    const field = within(ask).getByRole('textbox', { name: m.name() })
    await user.clear(field)
    await user.type(field, 'Print{Enter}')
    expect(within(ask).getByText(m.version_taken())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
    await user.clear(field)
    await user.type(field, 'Hall{Enter}')
    await waitFor(() => expect(tiles(part)).toContain('Hall'))
    expect(commandsIn(calls)).toEqual([{ type: 'renamePhotoVersion', assetId: 'a', from: 'Wall', to: 'Hall' }])
  })

  it('are let go of, which can be undone', async () => {
    const { user, calls } = await open({ edit: shown(print.edit), versions: [print, wall] })
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    await inMenuOf(user, tile(part, 'Wall'), m.version_drop())
    const said = await screen.findByText(m.version_dropped({ name: 'Wall' }))
    await waitFor(() => expect(tiles(part)).toEqual([everywhere('Print'), m.history_original()]))
    const toast = said.closest<HTMLElement>('[data-sonner-toast]')
    if (!toast) throw new Error('no toast')
    await user.click(within(toast).getByRole('button', { name: m.action_undo() }))
    await waitFor(() => expect(tiles(part)).toContain('Wall'))
    expect(commandsIn(calls)).toEqual([
      { type: 'dropPhotoVersion', assetId: 'a', name: 'Wall' },
      { type: 'keepPhotoVersion', assetId: 'a', name: 'Wall', edit: wall.edit },
    ])
  })

  it('have no menu on the original', async () => {
    const { user } = await open({ edit: shown(print.edit), versions: [print] })
    await user.keyboard('{Shift>}V{/Shift}')
    const part = await strip()
    fireEvent.contextMenu(tile(part, m.history_original()))
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)))
    expect(screen.queryByRole('menu')).toBeNull()
  })
})
