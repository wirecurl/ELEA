import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { copyColour, forgetCopiedColour } from '@/lib/copied-colour'
import { m } from '@/paraglide/messages'
import { commandsIn, empty, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, viewer } from '@/test/photo-editor'

editorEnvironment()

async function open(...mocked: Parameters<typeof api>) {
  const calls = api(...mocked)
  const app = renderApp('/photos/a')
  const dialog = await viewer()
  await within(dialog).findByRole('button', { name: m.menu_more() })
  return { ...app, calls, dialog, stage: dialog.querySelector('[data-viewer-stage]') ?? document.body }
}
const items = (menu: HTMLElement) =>
  within(menu)
    .getAllByRole('menuitem')
    .map((item) => [item.textContent, item.getAttribute('aria-keyshortcuts')].filter(Boolean).join(' '))
const submenu = async (user: Awaited<ReturnType<typeof open>>['user'], name: string) => {
  await user.click(screen.getByRole('menuitem', { name }))
  await waitFor(() => expect(screen.getAllByRole('menu')).toHaveLength(2))
  return screen.getAllByRole('menu')[1] ?? document.body
}

describe('the menus of the viewer', () => {
  it('hold the same behind a right click, the menu key and the button for more', async () => {
    const { user, dialog, stage } = await open(edited())

    await user.pointer({ keys: '[MouseRight]', target: stage })
    const byMouse = items(await screen.findByRole('menu'))
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    // The keys are the viewer's again.
    await waitFor(() => expect(document.activeElement).toBe(dialog))

    await user.keyboard('{Shift>}{F10}{/Shift}')
    expect(items(await screen.findByRole('menu'))).toEqual(byMouse)
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    expect(screen.getByRole('dialog')).toBe(dialog)

    await user.click(within(dialog).getByRole('button', { name: m.menu_more() }))
    expect(items(await screen.findByRole('menu'))).toEqual(byMouse)
    expect(byMouse.length).toBeLessThanOrEqual(10)
    expect(byMouse.at(0)).toContain(m.action_favourite())
    expect(byMouse.at(-1)).toContain(m.menu_trash())
  })

  it('leave the focus to the dialog they open, and the keys to the viewer after it', async () => {
    const { user, dialog, stage, calls } = await open()
    await user.pointer({ keys: '[MouseRight]', target: stage })
    await user.click(await screen.findByRole('menuitem', { name: m.menu_trash() }))
    const question = await screen.findByRole('alertdialog')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    expect(question.contains(document.activeElement)).toBe(true)

    await user.click(within(question).getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull())
    await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true))
    await user.keyboard('i')
    expect(await within(dialog).findByRole('complementary')).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
  })

  it('open with a long press, which neither hides the controls nor moves the photo', async () => {
    const { dialog, stage } = await open()
    const touch = { clientX: 10, clientY: 10 }
    const pointer = { ...touch, pointerId: 1, pointerType: 'touch', isPrimary: true }

    fireEvent.pointerDown(stage, pointer)
    fireEvent.touchStart(stage, { touches: [touch] })
    await act(() => new Promise((resolve) => setTimeout(resolve, 600)))
    expect(await screen.findByRole('menu')).toBeTruthy()
    fireEvent.pointerMove(stage, { ...pointer, clientX: 200 })
    expect(stage.hasAttribute('data-sliding')).toBe(false)
    fireEvent.touchEnd(stage, { changedTouches: [touch] })
    fireEvent.pointerUp(stage, { ...pointer, clientX: 200 })

    expect(screen.getAllByRole('menu')).toHaveLength(1)
    expect(dialog.dataset.controls).toBe('shown')
  })

  it('group what belongs together, each with its key', async () => {
    copyColour({ exposure: 1 })
    const { user, dialog } = await open(edited())
    await user.click(within(dialog).getByRole('button', { name: m.menu_more() }))
    await screen.findByRole('menu')
    const editing = await submenu(user, m.action_edit())
    const names = within(editing)
      .getAllByRole('menuitem')
      .map((item) => [item.querySelector('span')?.textContent, item.getAttribute('aria-keyshortcuts')])
    expect(names).toEqual([
      [m.menu_editor(), 'E'],
      [m.action_turn_left(), 'Shift+R'],
      [m.action_turn_right(), 'R'],
      [m.action_style(), null],
      [m.action_colour_copy(), 'C Control+C'],
      [m.action_colour_paste(), 'V Control+V'],
      [m.info_edit_reset(), null],
    ])
    forgetCopiedColour()
  })

  it('take the edit off', async () => {
    const { user, dialog, calls } = await open(edited())
    await user.click(within(dialog).getByRole('button', { name: m.menu_more() }))
    await screen.findByRole('menu')
    // The way of the mouse into a submenu needs a layout, which happy-dom has none of.
    fireEvent.click(within(await submenu(user, m.action_edit())).getByRole('menuitem', { name: m.info_edit_reset() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'resetPhotoEdit', assetIds: ['a'] }]))
  })

  it('show the original and switch back', async () => {
    const { user, dialog, stage } = await open(edited())
    const picture = await waitFor(() => {
      const found = dialog.querySelector('img[data-viewer-original]')
      if (!found) throw new Error('not there yet')
      return found
    })
    fireEvent.load(picture)
    await act(() => Promise.resolve())

    await user.pointer({ keys: '[MouseRight]', target: stage })
    await user.click(await screen.findByRole('menuitem', { name: m.edit_compare() }))
    expect(picture.classList.contains('invisible')).toBe(false)
    await user.pointer({ keys: '[MouseRight]', target: stage })
    await user.click(await screen.findByRole('menuitem', { name: m.viewer_edited_show() }))
    expect(picture.classList.contains('invisible')).toBe(true)
  })

  it('leave out what makes no sense for a video or an unedited photo', async () => {
    api(null, { 'GET /api/assets/v/video?codecs=': () => empty() })
    const { user } = renderApp('/photos/v')
    const dialog = await screen.findByRole('dialog')
    await user.click(await within(dialog).findByRole('button', { name: m.menu_more() }))
    await screen.findByRole('menu')
    expect(screen.queryByRole('menuitem', { name: m.action_edit() })).toBeNull()
    expect(screen.queryByRole('menuitem', { name: m.edit_compare() })).toBeNull()
    expect(
      within(await submenu(user, m.menu_view())).queryByRole('menuitem', { name: m.viewer_names_show() }),
    ).toBeNull()
  })

  it('leave the menu of the browser in a text field', async () => {
    const { user, dialog } = await open(null, { 'GET /api/libraries': () => json(200, []) })
    await user.keyboard('i')
    await user.click(await within(dialog).findByRole('button', { name: m.caption_add() }))
    const field = within(dialog).getByRole('textbox')
    expect(fireEvent.contextMenu(field)).toBe(true)
    expect(fireEvent.keyDown(field, { key: 'ContextMenu' })).toBe(true)
    expect(screen.queryByRole('menu')).toBeNull()
  })
})

describe('the shortcuts of the viewer', () => {
  it('are listed with a question mark, and Escape leads back to the photo', async () => {
    const { user, router, dialog } = await open()
    await user.keyboard('?')
    const list = await screen.findByRole('dialog', { name: m.shortcuts_title() })
    expect(within(list).getByText(m.shortcuts_original())).toBeTruthy()
    expect(within(list).getByText(m.action_correct_time())).toBeTruthy()

    // The keys it lists do nothing while it is open.
    await user.keyboard('i')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.shortcuts_title() })).toBeNull())
    expect(router.state.location.pathname).toBe('/photos/a')
    expect(within(dialog).queryByRole('complementary')).toBeNull()
    await user.keyboard('i')
    expect(await within(dialog).findByRole('complementary')).toBeTruthy()
  })
})
