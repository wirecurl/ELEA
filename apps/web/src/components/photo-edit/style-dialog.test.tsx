import { QueryClientProvider } from '@tanstack/react-query'
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ComponentProps } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { createQueryClient } from '@/lib/api/query-client'
import { copyColour, forgetCopiedColour } from '@/lib/copied-colour'
import { formatWallClock } from '@/lib/format'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, commandOf, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, openEditor, save, type User, viewer } from '@/test/photo-editor'
import { detail, entry } from '@/test/timeline'

import { StyleDialog } from './style-dialog'

editorEnvironment()
beforeEach(() => forgetCopiedColour())

const tile = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? document.body

async function selectAll() {
  const { user } = renderApp('/')
  await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
  for (const id of ['a', 'v'])
    await user.click(within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
  return { user, bar: await screen.findByRole('toolbar', { name: m.selection_label() }) }
}

/** Opens what the last button of the bar offers for editing. */
async function openEditing(user: User, bar: HTMLElement) {
  await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
  await user.click(await screen.findByRole('menuitem', { name: m.action_edit() }))
}

async function chooseStyle(user: User, bar: HTMLElement) {
  await openEditing(user, bar)
  // The way of the mouse into a submenu needs a layout, which happy-dom has none of.
  fireEvent.click(await screen.findByRole('menuitem', { name: m.action_style() }))
}

describe('looks for a selection', () => {
  it('lays a preset over the photos as strong as wanted, and takes it back', async () => {
    const warm = {
      id: 'p',
      name: 'Warm',
      group: null,
      adjustments: { temperature: 20 },
      notes: [],
      createdAt: '2026-12-01T10:00:00Z',
    }
    const calls = api(null, { 'GET /api/presets': () => json(200, [warm]) })
    const { user, bar } = await selectAll()
    await chooseStyle(user, bar)
    // The video among them is left out.
    const dialog = await screen.findByRole('dialog', { name: m.style_title({ count: 1, shown: '1' }) })
    const apply = within(dialog).getByRole('button', { name: m.style_apply({ count: 1, shown: '1' }) })
    expect(apply.hasAttribute('disabled')).toBe(true)
    expect(within(dialog).queryByRole('radio', { name: m.edit_look_none() })).toBeNull()

    await user.click(await within(dialog).findByRole('combobox', { name: m.edit_looks_collection() }))
    await user.click(await screen.findByRole('option', { name: m.edit_looks_ungrouped() }))
    await user.click(within(dialog).getByRole('radio', { name: 'Warm' }))
    const strength = await within(dialog).findByRole('slider', { name: m.edit_look_strength() })
    act(() => strength.focus())
    await user.keyboard('{Shift>}{ArrowLeft}{ArrowLeft}{/Shift}')
    const wand = within(dialog).getByRole('button', { name: m.edit_look_fit_each() })
    await user.click(wand)
    expect(await screen.findByText(m.edit_look_unfitted_each())).toBeTruthy()
    await user.click(wand)
    expect(await screen.findByText(m.edit_look_fitted_each())).toBeTruthy()
    await user.click(apply)

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(commandsIn(calls)).toEqual([
      {
        type: 'adjustPhotos',
        assetIds: ['a'],
        adjustments: { temperature: 20 },
        strength: 80,
        mode: 'style',
        name: 'Warm',
      },
    ])
    expect(await screen.findByText('Preset “Warm”, 80 %')).toBeTruthy()
    await user.click(await screen.findByRole('button', { name: m.action_undo() }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    const { id } = commandOf(calls.find((call) => call.path === '/api/commands'))
    expect(commandsIn(calls)[1]).toEqual({ type: 'undoPhotoEdit', commandId: id })
  })

  it('stays open when the look cannot be applied', async () => {
    api(null, { 'POST /api/commands': () => apiError(400, 'unknown_look') })
    const { user, bar } = await selectAll()
    await chooseStyle(user, bar)
    const dialog = await screen.findByRole('dialog')
    await user.click(await within(dialog).findByRole('radio', { name: m.look_deep() }))
    await within(dialog).findByRole('slider', { name: m.edit_look_strength() })
    await user.click(within(dialog).getByRole('button', { name: m.style_apply({ count: 1, shown: '1' }) }))

    expect(await screen.findByText(m.error_unknown_look())).toBeTruthy()
    expect(within(dialog).getByRole('radio', { name: m.look_deep() }).getAttribute('aria-checked')).toBe('true')
  })

  it('has every photo fitted even when the one it shows cannot be', async () => {
    const calls = api(null, { 'POST /api/assets/a/fitted': () => apiError(409, 'not_ready') })
    const { user, bar } = await selectAll()
    await chooseStyle(user, bar)
    const dialog = await screen.findByRole('dialog')
    expect(await within(dialog).findByText(m.style_preview_exact())).toBeTruthy()
    await user.click(within(dialog).getByRole('radio', { name: m.look_auto() }))
    await user.click(within(dialog).getByRole('button', { name: m.style_apply({ count: 1, shown: '1' }) }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toEqual({
      type: 'adjustPhotos',
      assetIds: ['a'],
      adjustments: {},
      strength: 100,
      mode: 'style',
    })
  })
})

/** The dialog for photos, without the app around it. */
function openFor(photos: string[], onApply: ComponentProps<typeof StyleDialog>['onApply'], pending = false) {
  const client = createQueryClient({ onSessionEnded: () => undefined })
  const onOpenChange = vi.fn()
  const dialog = (waits: boolean) => (
    <QueryClientProvider client={client}>
      <StyleDialog open photos={photos} pending={waits} onApply={onApply} onOpenChange={onOpenChange} />
    </QueryClientProvider>
  )
  const { rerender } = render(dialog(pending))
  return { user: userEvent.setup(), onOpenChange, wait: (waits: boolean) => rerender(dialog(waits)) }
}

describe('laying a look on many photos', () => {
  const photos = ['a', ...Array.from({ length: 149 }, (_, index) => `p${index}`)]
  const shown = (count: number) => ({ count, shown: String(count) })

  it('says how far it is', async () => {
    api()
    let report: (answered: number) => void = () => undefined
    const { user, wait } = openFor(photos, (_photos, _style, { onProgress }) => {
      report = onProgress
      return new Promise(() => undefined)
    })
    await user.click(await screen.findByRole('radio', { name: m.look_deep() }))
    await screen.findByRole('slider', { name: m.edit_look_strength() })
    await user.click(screen.getByRole('button', { name: m.style_apply(shown(150)) }))
    wait(true)
    act(() => report(100))
    expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('100')
    expect(screen.getByText(m.style_progress({ done: '100', total: '150' }))).toBeTruthy()
  })

  it('names the photos that were not ready and tries those again', async () => {
    const late = ['a', 'p1', 'p2', 'p3']
    const nameless = detail(entry('p3', '2024-06', 21))
    api(null, {
      'GET /api/assets/p1': () => json(200, detail(entry('p1', '2024-06', 20))),
      'GET /api/assets/p2': () => apiError(503, 'internal'),
      'GET /api/assets/p3': () =>
        json(200, { ...nameless, resources: nameless.resources.map((file) => ({ ...file, originalFilename: null })) }),
    })
    const onApply = vi.fn<ComponentProps<typeof StyleDialog>['onApply']>(async (ids, _style, { onLeftOut }) => {
      if (ids.length > late.length) onLeftOut(late)
      return true
    })
    const { user, onOpenChange } = openFor(photos, onApply)
    await user.click(await screen.findByRole('radio', { name: m.look_deep() }))
    await screen.findByRole('slider', { name: m.edit_look_strength() })
    await user.click(screen.getByRole('button', { name: m.style_apply(shown(150)) }))

    expect(await screen.findByRole('heading', { name: m.style_late_title(shown(4)) })).toBeTruthy()
    expect(await screen.findByText('p1.jpg')).toBeTruthy()
    expect(screen.getByText('a.jpg')).toBeTruthy()
    expect(screen.getByText(formatWallClock('2024-06-21T12:00:00'))).toBeTruthy()
    expect(screen.getByText(m.style_late_more(shown(1)))).toBeTruthy()
    expect(onOpenChange).not.toHaveBeenCalled()
    await user.click(screen.getByRole('button', { name: m.error_retry() }))
    await waitFor(() => expect(onOpenChange).toHaveBeenCalledWith(false))
    expect(onApply.mock.calls.map(([ids]) => ids.length)).toEqual([150, 4])
    expect(onApply.mock.calls[1]?.[1]).toEqual(onApply.mock.calls[0]?.[1])
  })
})

describe('copying light and colour', () => {
  it('gives them to other photos, from the viewer to a selection', async () => {
    const adjustments = { exposure: 1, look: { name: 'mist', strength: 50 } }
    const calls = api(edited({ settings: { ...UNEDITED, quarterTurns: 1, adjustments } }))
    const { user, router } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('v')
    expect(await screen.findByText(m.colour_paste_none({ key: 'C' }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    expect(screen.getByText(`Look Mist, 50 %. ${m.colour_copied_hint({ key: 'V' })}`)).toBeTruthy()
    await user.keyboard('v')

    const look = { name: 'mist', strength: 100 }
    const pasted = {
      type: 'adjustPhotos',
      assetIds: ['a'],
      adjustments,
      strength: 100,
      mode: 'replace',
      style: { adjustments: { look }, exact: true, strength: 50, own: { exposure: 1 }, fitted: { exposure: 1, look } },
    }
    await waitFor(() => expect(commandsIn(calls)).toEqual([pasted]))
    await user.keyboard('{Control>}v{/Control}')
    await waitFor(() => expect(commandsIn(calls)).toEqual([pasted, pasted]))
    await user.keyboard('{Meta>}v{/Meta}')
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(3))
    expect(router.state.location.pathname).toBe('/photos/a')
  })

  it('says when there is nothing to copy, and says why not for several photos', async () => {
    const calls = api()
    const { user, bar } = await selectAll()
    const item = async (name: string | RegExp) => screen.findByRole('menuitem', { name })
    await openEditing(user, bar)
    expect(await item(m.action_style())).toBeTruthy()
    const blocked = [
      [m.action_colour_copy(), m.colour_copy_several()],
      [m.action_colour_paste(), m.colour_paste_none({ key: 'C' })],
    ] as const
    for (const [name, reason] of blocked) {
      const entry = await item(new RegExp(`^${name}`))
      expect(entry.getAttribute('aria-disabled')).toBe('true')
      expect(within(entry).getByText(reason)).toBeTruthy()
    }
    await user.keyboard('{Escape}{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_copy_several())).toBeTruthy()
    await user.click(within(bar).getByRole('button', { name: m.selection_clear() }))

    await user.pointer({ keys: '[MouseRight]', target: tile('a') })
    await user.click(await item(m.action_edit()))
    fireEvent.click(await item(m.action_colour_copy()))
    expect(await screen.findByText(m.colour_copy_none())).toBeTruthy()
    await user.keyboard('v')
    expect(commandsIn(calls)).toEqual([])
  })

  it('takes both keys on the focused tile and on a selection, whose videos stay as they are', async () => {
    const adjustments = { contrast: 20 }
    const calls = api(edited({ settings: { ...UNEDITED, adjustments } }))
    const { user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
    tile('a').focus()
    await user.keyboard('{Control>}c{/Control}')
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    for (const id of ['a', 'v'])
      await user.click(within(tile(id).parentElement ?? document.body).getByRole('button', { name: m.tile_select() }))
    await user.keyboard('{Control>}v{/Control}')
    await waitFor(() => expect(commandsIn(calls)).toMatchObject([{ assetIds: ['a'], adjustments, mode: 'replace' }]))
  })

  it('says that videos have none', async () => {
    const calls = api()
    const { user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="v"]')).toBeTruthy())
    tile('v').focus()
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_only_photos())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
  })

  it('leaves selected text to the browser', async () => {
    const calls = api(edited({ settings: { ...UNEDITED, adjustments: { contrast: 20 } } }))
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()
    getSelection()?.selectAllChildren(dialog)
    expect(fireEvent.keyDown(dialog, { key: 'c', ctrlKey: true })).toBe(true)
    expect(fireEvent.keyDown(dialog, { key: 'v', ctrlKey: true })).toBe(true)
    expect(screen.queryByText(m.colour_copied())).toBeNull()
    getSelection()?.removeAllRanges()
    expect(fireEvent.keyDown(dialog, { key: 'c', ctrlKey: true })).toBe(false)
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    // The other keys of the browser stay its own.
    expect(fireEvent.keyDown(dialog, { key: 'r', ctrlKey: true })).toBe(true)
    await user.keyboard('{Escape}')
    expect(commandsIn(calls)).toEqual([])
  })

  it('takes the settings of the editor as they are now, and pastes them as one step', async () => {
    const calls = api()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.keyboard('v')
    expect(await screen.findByText(m.colour_paste_none({ key: 'C' }))).toBeTruthy()
    await user.keyboard('c')
    expect(await screen.findByText(m.colour_copy_none())).toBeTruthy()

    copyColour({ exposure: 1, contrast: 20 })
    await user.keyboard('r{Control>}v{/Control}')
    await user.keyboard('{Control>}z{/Control}c')
    expect(screen.queryByText(m.colour_copied())).toBeNull()
    await user.keyboard('{Control>}y{/Control}{Control>}c{/Control}')
    expect(await screen.findByText(m.colour_copied())).toBeTruthy()
    await save(user, editor)
    await waitFor(() =>
      expect(commandsIn(calls)).toMatchObject([
        { type: 'setPhotoEdit', edit: { quarterTurns: 1, adjustments: { exposure: 1, contrast: 20 } } },
      ]),
    )
  })
})
