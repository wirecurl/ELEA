import { screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { m } from '@/paraglide/messages'
import { renderApp } from '@/test/app'
import { api, editorEnvironment } from '@/test/photo-editor'

editorEnvironment()

const overview = () => screen.findByRole('dialog', { name: m.shortcuts_title() })

describe('the overview of the shortcuts', () => {
  it('has those of the page, and gives the focus back', async () => {
    api()
    const { user } = renderApp('/')
    const tile = await waitFor(() => {
      const found = document.querySelector<HTMLElement>('[data-asset-id="a"]')
      if (!found) throw new Error('not there yet')
      return found
    })
    tile.focus()

    await user.keyboard('?')
    const photos = await overview()
    for (const title of [m.shortcuts_grid(), m.shortcuts_photos(), m.shortcuts_everywhere()])
      expect(within(photos).getByRole('heading', { name: title })).toBeTruthy()
    // Every way to do it is there.
    const copy = within(photos).getByText(m.action_colour_copy()).parentElement
    expect([...(copy?.querySelectorAll('kbd') ?? [])].map((key) => key.textContent)).toEqual(['C', 'Ctrl+C'])

    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    await waitFor(() => expect(document.activeElement).toBe(tile))
  })

  it('has only those that work everywhere where a page has none, and opens from the user menu', async () => {
    api()
    const { user } = renderApp('/albums')
    await user.click(await screen.findByRole('button', { name: m.user_menu_label() }))
    await user.click(await screen.findByRole('menuitem', { name: m.shortcuts_title() }))
    const dialog = await overview()
    expect(
      within(dialog)
        .getAllByRole('heading', { level: 3 })
        .map((title) => title.textContent),
    ).toEqual([m.shortcuts_everywhere()])
  })

  it('stays away while a question mark is typed', async () => {
    api()
    const { user } = renderApp('/')
    const field = await screen.findByRole('searchbox', { name: m.search_label() })
    await user.type(field, 'who?')
    expect(field).toHaveProperty('value', 'who?')
    expect(screen.queryByRole('dialog')).toBeNull()
  })
})
