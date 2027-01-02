import { within } from '@testing-library/react'

import type { Mask, MaskSubject } from '@/lib/api/schema.gen'
import { type Laying, withImprovement } from '@/lib/improvements'
import { tidyMask } from '@/lib/masks'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { json } from './api'
import { edited, type User } from './photo-editor'

export const withMasks = (...masks: Mask[]) => edited({ settings: { ...UNEDITED, masks } })

export const server = (extra: object) => ({
  'GET /api/server': () =>
    json(200, { version: '1.0.0', needsSetup: false, passkeys: false, copying: 2, linking: 1, ...extra }),
})

/** The tiles of what is called so. */
export const offeredFor = (editor: HTMLElement, name: string) => {
  const group = within(editor).queryByRole('radiogroup', { name })
  return group ? within(group).getAllByRole('radio') : []
}
export const isChecked = (entry: HTMLElement) => entry.getAttribute('aria-checked') === 'true'
export const tile = (editor: HTMLElement, name: string) => within(editor).getByRole('radio', { name })
export const strength = (editor: HTMLElement) => within(editor).queryByRole('slider', { name: m.edit_look_strength() })
export const valueOf = (editor: HTMLElement) => strength(editor)?.getAttribute('aria-valuenow')
export const says = (editor: HTMLElement, text: string) => within(editor).queryByText(text, { exact: false }) !== null
export const button = (editor: HTMLElement, name: string) => within(editor).getByRole('button', { name })
export const undo = (user: User, editor: HTMLElement) => user.click(button(editor, m.edit_undo()))

/** What the masks of an improvement are. */
export function masksOf(next: Laying, subject: MaskSubject, before: Mask[] = []): Mask[] {
  const made = withImprovement(before, next, subject, undefined)
  if (typeof made === 'string') throw new Error(made)
  return made.map(tidyMask)
}
