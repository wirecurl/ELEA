import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { PencilIcon } from 'lucide-react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'
import type { EntryGroups } from '@/lib/entries'

import { EntryContextMenu, EntryMenu } from './entry-menus'

afterEach(() => {
  vi.useRealTimers()
  document.getSelection()?.removeAllRanges()
})

function setup({ empty = false }: { empty?: boolean } = {}) {
  const run = vi.fn()
  const opened = vi.fn()
  const groups: EntryGroups = empty ? [[]] : [[{ key: 'rename', label: 'Rename', icon: PencilIcon, run }]]
  render(
    <EntryContextMenu groups={groups} render={<div data-testid="thing" />}>
      <button type="button" onClick={opened}>
        Summer
      </button>
      <span>On the lake</span>
      <input aria-label="Caption" />
      <EntryMenu label="Actions" groups={groups} />
    </EntryContextMenu>,
  )
  return { run, opened, user: userEvent.setup(), button: screen.getByRole('button', { name: 'Summer' }) }
}

/** Asks for the menu with the right button; whether the browser's own was kept from opening. */
const rightClick = (target: HTMLElement) => {
  fireEvent.pointerDown(target, { button: 2, pointerType: 'mouse' })
  return !fireEvent.contextMenu(target, { button: 2 })
}

describe('a context menu', () => {
  it('opens with a right click and does what the entry says', async () => {
    const { run, user, button } = setup()
    expect(rightClick(button)).toBe(true)
    await user.click(await screen.findByRole('menuitem', { name: 'Rename' }))
    expect(run).toHaveBeenCalledOnce()
  })

  it.each(['{ContextMenu}', '{Shift>}{F10}{/Shift}'])('opens with %s and gives the focus back', async (keys) => {
    const { user, button } = setup()
    button.focus()
    await user.keyboard(keys)
    await screen.findByRole('menuitem', { name: 'Rename' })
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    expect(document.activeElement).toBe(button)
  })

  it('leaves a field, selected text and what has nothing to offer to the browser', () => {
    setup()
    expect(rightClick(screen.getByRole('textbox', { name: 'Caption' }))).toBe(false)
    const text = screen.getByText('On the lake')
    document.getSelection()?.selectAllChildren(text)
    expect(rightClick(text)).toBe(false)
    expect(rightClick(screen.getByRole('button', { name: 'Summer' }))).toBe(true)
  })

  it('stays away without entries', () => {
    const { button } = setup({ empty: true })
    expect(rightClick(button)).toBe(false)
    expect(screen.queryByRole('menu')).toBeNull()
  })

  it('opens with a long press, whose end opens nothing under the finger', async () => {
    const { opened, button } = setup()
    vi.useFakeTimers()
    fireEvent.touchStart(button, { touches: [{ clientX: 5, clientY: 5 }] })
    vi.advanceTimersByTime(600)
    vi.useRealTimers()
    await screen.findByRole('menuitem', { name: 'Rename' })
    fireEvent.touchEnd(button)
    expect(fireEvent.mouseDown(button), 'the menu keeps the focus').toBe(false)
    fireEvent.click(button)
    expect(opened).not.toHaveBeenCalled()
    fireEvent.click(button)
    expect(opened).toHaveBeenCalledOnce()
  })

  it('closes in a dialog without closing that', async () => {
    const onOpenChange = vi.fn()
    render(
      <Dialog open onOpenChange={onOpenChange}>
        <DialogContent>
          <DialogTitle>Links</DialogTitle>
          <EntryContextMenu
            groups={[[{ key: 'revoke', label: 'Revoke', icon: PencilIcon, run: vi.fn() }]]}
            render={<div />}
          >
            Family
          </EntryContextMenu>
        </DialogContent>
      </Dialog>,
    )
    const user = userEvent.setup()
    await user.pointer({ keys: '[MouseRight]', target: screen.getByText('Family') })
    await screen.findByRole('menuitem', { name: 'Revoke' })
    const backdrop = document.querySelector('[data-slot="context-menu-backdrop"]')
    if (!backdrop) throw new Error('nothing over the dialog')

    await user.click(backdrop)

    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    expect(onOpenChange).not.toHaveBeenCalled()
  })

  it('does not take a right click in another menu for its own', async () => {
    const { user } = setup()
    await user.click(screen.getByRole('button', { name: 'Actions' }))
    rightClick(await screen.findByRole('menuitem', { name: 'Rename' }))
    expect(screen.getAllByRole('menu')).toHaveLength(1)
  })
})
