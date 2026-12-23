import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, expect, vi } from 'vitest'

import type { Asset, AssetEdit, PhotoEdit } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'

import { applied, empty, json, mockApi } from './api'
import { me, type renderApp, shellApi } from './app'
import { withWindowLayout } from './layout'
import { bucket, detail, entry, personal, withLayoutWidth } from './timeline'
import { withMotionTokens } from './tokens'

/** Lays out the page and gives the photo a preview, which happy-dom loads none of. */
export function editorEnvironment() {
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
}

export const photo = entry('a', '2024-06', 20, { thumbhash: 'AAAA' })
export const film = entry('v', '2024-06', 10, { kind: 'video' })
export const turned: PhotoEdit = { ...UNEDITED, quarterTurns: 1 }
export const rendering = { id: 'a-edited', width: 2000, height: 3000, size: 1_234_000 }
export const edited = (extra: Partial<AssetEdit> = {}): AssetEdit => ({
  settings: turned,
  state: 'ready',
  rendering,
  ...extra,
})

export function api(
  edit: AssetEdit | null = null,
  overrides: Parameters<typeof mockApi>[0] = {},
  extra: Partial<Asset> = {},
) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 2)]),
    'GET /api/timeline?scope=all&month=2024-06': () => json(200, [photo, film]),
    'GET /api/assets/a': () => json(200, detail(photo, { edit, ...extra })),
    'GET /api/assets/v': () => json(200, detail(film)),
    'GET /api/assets/a/preview?unedited=true&v=a-r': () => empty(),
    'GET /api/assets/a/edits': () => json(200, { entries: [] }),
    'POST /api/commands': applied,
    ...overrides,
  })
}

export type User = ReturnType<typeof renderApp>['user']

export const viewer = async () => {
  const dialog = await screen.findByRole('dialog')
  await within(dialog).findByRole('button', { name: m.action_edit() })
  return dialog
}
export const findEditor = () => screen.findByRole('dialog', { name: m.edit_title() })

/** Opens the editor over the viewer and loads the preview it draws. */
export async function openEditor(user: User) {
  await viewer()
  await user.keyboard('e')
  const editor = await findEditor()
  const image = editor.querySelector('img')
  if (!image) throw new Error('no preview')
  expect(image.getAttribute('src')).toBe('/api/assets/a/preview?unedited=true')
  await within(editor).findByRole('button', { name: m.ui_save() })
  fireEvent.load(image)
  await waitFor(() => expect(pixels(editor)).not.toBe(''))
  return editor
}

/** What the editor says below the photo, after the note over it. */
export const pixels = (editor: HTMLElement) => within(editor).getAllByRole('status').at(-1)?.textContent
export const save = (user: User, editor: HTMLElement) =>
  user.click(within(editor).getByRole('button', { name: m.ui_save() }))
export const pressed = (editor: HTMLElement, name: string) =>
  within(editor).getByRole('button', { name }).getAttribute('aria-pressed')
