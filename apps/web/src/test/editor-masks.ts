import { screen, waitFor, within } from '@testing-library/react'
import { expect } from 'vitest'

import { m } from '@/paraglide/messages'

import { type ApiCall, commandsIn } from './api'
import { openEditor, save, type User } from './photo-editor'

export async function openMasks(user: User) {
  const editor = await openEditor(user)
  await user.click(within(editor).getByRole('tab', { name: m.edit_masks() }))
  await within(editor).findByRole('button', { name: m.edit_mask_add() })
  return editor
}

export async function addMask(user: User, editor: HTMLElement, kind: string) {
  await user.click(within(editor).getByRole('button', { name: m.edit_mask_add() }))
  await user.click(await screen.findByRole('menuitem', { name: kind }))
}

export const named = (kind: string, number: number) => m.edit_mask_name({ kind, number })
export const settingsFor = (editor: HTMLElement, name: string) => within(editor).getByRole('region', { name })
export const entries = (editor: HTMLElement) => {
  const list = within(editor).queryByRole('list', { name: m.edit_masks() })
  return list ? within(list).getAllByRole('button') : []
}
export const names = (editor: HTMLElement) => entries(editor).map(({ textContent }) => textContent)
export const current = (editor: HTMLElement) =>
  entries(editor).find((entry) => entry.hasAttribute('aria-current'))?.textContent

/** What was saved last. */
export async function saved(user: User, editor: HTMLElement, calls: ApiCall[]) {
  await save(user, editor)
  await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
  const [command] = commandsIn(calls)
  if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
  return command
}
