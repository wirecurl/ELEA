import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { PencilIcon } from 'lucide-react'
import { describe, expect, it, vi } from 'vitest'

import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu'

import { IconButton, IconLink } from './icon-button'

const tooltip = () => document.querySelector('[data-slot="tooltip-content"]')?.textContent

describe('an icon button', () => {
  it('says its name and key once the keyboard reaches it, and only once', async () => {
    const run = vi.fn()
    const user = userEvent.setup()
    render(
      <IconButton label="Rename" shortcut="E" onClick={run}>
        <PencilIcon />
      </IconButton>,
    )
    const button = screen.getByRole('button', { name: 'Rename' })
    expect(button.hasAttribute('title')).toBe(false)
    expect(button.getAttribute('aria-keyshortcuts')).toBe('E')
    expect(tooltip()).toBeUndefined()
    await user.tab()
    await waitFor(() => expect(tooltip()).toBe('Rename (E)'))
    await user.keyboard('{Enter}')
    expect(run).toHaveBeenCalledOnce()
  })

  it('stays within reach while something blocks it, and says what', async () => {
    const run = vi.fn()
    const user = userEvent.setup()
    render(
      <IconButton label="Rename" blocked="It is not yours." onClick={run}>
        <PencilIcon />
      </IconButton>,
    )
    await user.tab()
    const button = screen.getByRole('button', { name: 'Rename' })
    expect(document.activeElement).toBe(button)
    expect(button.getAttribute('aria-description')).toBe('It is not yours.')
    await waitFor(() => expect(tooltip()).toBe('Rename: It is not yours.'))
    await user.keyboard('{Enter}')
    expect(run).not.toHaveBeenCalled()
  })

  it('opens a menu, which gives the focus back to it', async () => {
    const user = userEvent.setup()
    render(
      <DropdownMenu>
        <DropdownMenuTrigger render={<IconButton label="Actions" />}>
          <PencilIcon />
        </DropdownMenuTrigger>
        <DropdownMenuContent>
          <DropdownMenuItem>Rename</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>,
    )
    const button = screen.getByRole('button', { name: 'Actions' })
    await user.tab()
    await waitFor(() => expect(tooltip()).toBe('Actions'))
    await user.keyboard('{Enter}')
    await screen.findByRole('menuitem', { name: 'Rename' })
    expect(button.getAttribute('aria-expanded')).toBe('true')
    await waitFor(() => expect(tooltip()).toBeUndefined())
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    expect(document.activeElement).toBe(button)
  })
})

it('an icon link is a link with a name', async () => {
  const user = userEvent.setup()
  render(
    <IconLink label="Download" render={<a href="/file" download />}>
      <PencilIcon />
    </IconLink>,
  )
  expect(screen.getByRole('link', { name: 'Download' }).getAttribute('href')).toBe('/file')
  await user.tab()
  await waitFor(() => expect(tooltip()).toBe('Download'))
})
