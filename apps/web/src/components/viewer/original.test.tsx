import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { HOLD_MS } from '@/components/photo-edit/use-peek'
import type { Asset, AssetResource } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, empty, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { api, edited, editorEnvironment, photo, viewer } from '@/test/photo-editor'
import { detail, entry } from '@/test/timeline'

import { NOTE_MS } from './use-original'

editorEnvironment()
afterEach(() => vi.useRealTimers())

const UNEDITED_PREVIEW = '/api/assets/a/preview?unedited=true&v=a-r'
const file = (id: string, extra: Partial<AssetResource>): AssetResource => ({
  id,
  role: 'photo',
  sha256: id.padEnd(64, '0'),
  size: 1000,
  originalFilename: `${id}.jpg`,
  mimeType: 'image/jpeg',
  width: 3000,
  height: 2000,
  durationMs: null,
  cameraRaw: false,
  createdAt: '2026-01-01T00:00:00Z',
  ...extra,
})
/** An iPhone's edit beside the photo it was made of. */
const phoneEdit = [file('a-1', { mimeType: 'image/heic' }), file('a-2', { role: 'fullSizePhoto' })]

const picture = () => document.querySelector<HTMLImageElement>('img[data-viewer-original]')
const shows = () => picture()?.classList.contains('invisible') === false
const note = (dialog: HTMLElement) =>
  within(dialog)
    .getAllByRole('status')
    .map((status) => status.textContent)
    .join('')
const settled = (ms: number) => act(() => new Promise((resolve) => setTimeout(resolve, ms)))

async function open(extra: Parameters<typeof api>) {
  const calls = api(...extra)
  const app = renderApp('/photos/a')
  return { ...app, calls, dialog: await viewer() }
}
const load = async () => {
  await waitFor(() => expect(picture()).toBeTruthy())
  fireEvent.load(picture() ?? document.body)
  await settled(0)
}

describe('the original in the viewer', () => {
  it('shows with O, and the edit again with the next', async () => {
    const { user, dialog } = await open([edited()])
    await load()
    expect(picture()?.getAttribute('src')).toBe(UNEDITED_PREVIEW)
    expect(shows()).toBe(false)

    await user.keyboard('o')
    expect(shows()).toBe(true)
    expect(note(dialog)).toBe(m.viewer_original())
    expect(dialog.querySelector('img[src="/api/assets/a/preview?v=AAAA"]')?.closest('.invisible')).toBeTruthy()

    // With caps lock on.
    await user.keyboard('O')
    expect(shows()).toBe(false)
    expect(note(dialog)).toBe('')
  })

  it('shows for as long as O is held, wherever the key comes up', async () => {
    const { user, dialog } = await open([edited()])
    await load()

    await user.keyboard('{o>}')
    fireEvent.keyDown(dialog, { key: 'o', repeat: true })
    await settled(HOLD_MS)
    expect(shows()).toBe(true)
    fireEvent.keyUp(document.body, { key: 'o' })
    expect(shows()).toBe(false)

    fireEvent.keyDown(dialog, { key: 'o' })
    await settled(HOLD_MS)
    fireEvent.blur(window)
    expect(shows()).toBe(false)
  })

  it('leaves the key with a modifier alone', async () => {
    const { dialog } = await open([edited()])
    await load()
    for (const modifier of ['ctrlKey', 'metaKey', 'altKey'])
      expect(fireEvent.keyDown(dialog, { key: 'o', [modifier]: true })).toBe(true)
    expect(shows()).toBe(false)
  })

  it('switches with a click on the badge, which names the key, and shows while it is held', async () => {
    const { user, dialog } = await open([edited()])
    await load()
    const badge = within(dialog).getByRole('button', { name: `${m.viewer_edited()}: ${m.edit_compare()}` })
    expect(badge.getAttribute('aria-keyshortcuts')).toBe('O')

    await user.click(badge)
    expect(shows()).toBe(true)
    expect(badge.getAttribute('aria-pressed')).toBe('true')
    await user.click(badge)
    expect(shows()).toBe(false)

    await user.pointer({ keys: '[MouseLeft>]', target: badge })
    expect(shows()).toBe(true)
    await settled(HOLD_MS)
    await user.pointer({ keys: '[/MouseLeft]', target: badge })
    expect(shows()).toBe(false)
  })

  it('keeps the edit until the original has loaded', async () => {
    const { user, dialog } = await open([edited()])
    await waitFor(() => expect(picture()).toBeTruthy())

    await user.keyboard('o')
    expect(shows()).toBe(false)
    expect(note(dialog)).toBe(m.viewer_original_loading())
    await load()
    expect(shows()).toBe(true)
    expect(note(dialog)).toBe(m.viewer_original())
  })

  it('ends when stepping on', async () => {
    const next = entry('b', '2024-06', 19)
    const { user, router, dialog } = await open([
      edited(),
      {
        'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [photo, next]),
        'GET /api/assets/b': () => json(200, detail(next)),
      },
    ])
    await load()
    await user.keyboard('o')
    expect(note(dialog)).toBe(m.viewer_original())
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/a'))
    expect(note(dialog)).toBe('')
  })

  it('keeps the part of the photo that shows, and goes back to exactly it', async () => {
    const settings = { ...UNEDITED, crop: { left: 0.5, top: 0, width: 0.5, height: 0.5 } }
    const { user, dialog } = await open([
      edited({ settings, rendering: { id: 'a-edited', width: 1500, height: 1000, size: 1 } }),
    ])
    await load()
    const transform = () => dialog.querySelector<HTMLElement>('[data-viewer-zoom]')?.style.transform

    await user.keyboard('+')
    const before = transform()
    await user.keyboard('o')
    // Half as wide a crop, twice as large as fitting, is four times as large as the whole photo fitting.
    expect(transform()).toContain('scale(4)')
    await user.keyboard('o')
    expect(transform()).toBe(before)
  })

  it('says of a photo without an edit that it is the original', async () => {
    const { user, dialog } = await open([])
    await user.keyboard('o')
    expect(note(dialog)).toBe(m.viewer_original_same())
    expect(picture()).toBeNull()
    await settled(NOTE_MS)
    expect(note(dialog)).toBe('')
  })

  it.each([
    ['the camera’s JPEG', 'processed'],
    ['the RAW', 'raw'],
  ] as const)('takes %s of a pair for the original when that shows', async (_, display) => {
    const raw = file('a-0', { role: 'alternatePhoto', mimeType: 'image/x-sony-arw', cameraRaw: true })
    const { user, dialog } = await open([null, {}, { display, resources: [file('a-r', {}), raw] }])
    await user.keyboard('o')
    expect(note(dialog)).toBe(m.viewer_original_same())
  })

  describe('of a photo edited on a phone', () => {
    const PREVIEW = '/api/assets/a/resources/a-1/preview'
    const opened = (answer: () => Response, edit: Parameters<typeof api>[0] = null) =>
      open([edit, { [`GET ${PREVIEW}`]: answer }, { resources: phoneEdit }])

    it('is the server’s picture of the untouched photo, also after an edit made here', async () => {
      const { user, dialog } = await opened(() => empty(), edited())
      await load()
      expect(picture()?.getAttribute('src')).toBe(PREVIEW)
      await user.click(within(dialog).getByRole('button', { name: `${m.viewer_edited()}: ${m.edit_compare()}` }))
      expect(note(dialog)).toBe(m.viewer_original())
    })

    it('is waited for while the server makes it', async () => {
      let made = false
      const { user, dialog, calls } = await opened(() => (made ? empty() : apiError(404, 'not_ready')))
      await user.keyboard('o')
      await waitFor(() => expect(calls.some(({ path }) => path === PREVIEW)).toBe(true))
      expect(note(dialog)).toBe(m.viewer_original_loading())
      expect(picture()).toBeNull()

      made = true
      await load()
      expect(note(dialog)).toBe(m.viewer_original())
    })

    it('is said to be missing when the server cannot make it, and asked for again with the next O', async () => {
      let answer = () => apiError(404, 'rendition_unavailable')
      const { user, dialog } = await opened(() => answer())
      await user.keyboard('o')
      await waitFor(() => expect(note(dialog)).toBe(m.viewer_original_unshowable()))
      await settled(NOTE_MS)
      expect(note(dialog)).toBe('')

      answer = () => empty()
      await user.keyboard('o')
      expect(note(dialog)).toBe(m.viewer_original_loading())
      await load()
      expect(note(dialog)).toBe(m.viewer_original())
    })

    it('gets another try when the picture did not load', async () => {
      const { user, dialog } = await opened(() => empty())
      await waitFor(() => expect(picture()).toBeTruthy())
      fireEvent.error(picture() ?? dialog)
      expect(note(dialog)).toBe('')

      await user.keyboard('o')
      expect(note(dialog)).toBe(m.viewer_original_loading())
      fireEvent.error(picture() ?? dialog)
      expect(note(dialog)).toBe(m.viewer_original_unshowable())
    })

    it('is not asked for of a photo that is stepped past', async () => {
      const next = entry('b', '2024-06', 19)
      const calls = api(
        null,
        {
          [`GET ${PREVIEW}`]: () => empty(),
          'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [photo, next]),
          'GET /api/assets/b': () => json(200, detail(next)),
        },
        { resources: phoneEdit },
      )
      const { user } = renderApp('/photos/a')
      await viewer()
      await user.keyboard('{ArrowRight}')
      await settled(500)
      expect(calls.filter(({ path }) => path === PREVIEW)).toEqual([])
    })
  })

  it('does not take the key for a video', async () => {
    api(null, { 'GET /api/assets/v/video?codecs=': () => empty() })
    renderApp('/photos/v')
    const dialog = await screen.findByRole('dialog')
    await within(dialog).findByRole('button', { name: m.action_trash() })
    expect(fireEvent.keyDown(dialog, { key: 'o' })).toBe(true)
    expect(note(dialog)).not.toContain(m.viewer_original_same())
  })

  it('leaves the key to a text field', async () => {
    const { user, dialog } = await open([edited(), {}, { caption: 'Lake' } satisfies Partial<Asset>])
    await load()
    await user.keyboard('i')
    await user.click(await screen.findByRole('button', { name: m.caption_edit() }))
    const field = await screen.findByRole('textbox')
    await user.type(field, 'o')
    expect(field).toHaveProperty('value', 'Lakeo')
    expect(note(dialog)).toBe('')
  })
})
