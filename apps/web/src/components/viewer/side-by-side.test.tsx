import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { AssetResource } from '@/lib/api/schema.gen'
import { readsHeic } from '@/lib/heic'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, commandsIn, empty, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { withResizeObserver } from '@/test/layout'
import { api, edited, editorEnvironment, viewer } from '@/test/photo-editor'

vi.mock('@/lib/heic')
editorEnvironment()

const crop = { left: 0.5, top: 0, width: 0.5, height: 0.5 }
const cropped = edited({
  settings: { ...UNEDITED, crop },
  rendering: { id: 'a-edited', width: 1500, height: 1000, size: 1 },
})
const phoneEdit: AssetResource[] = (
  [
    ['a-1', 'photo', 'image/heic'],
    ['a-2', 'fullSizePhoto', 'image/jpeg'],
  ] as const
).map(([id, role, mimeType]) => ({
  id,
  role,
  mimeType,
  sha256: id.padEnd(64, '0'),
  size: 1000,
  originalFilename: null,
  width: 3000,
  height: 2000,
  durationMs: null,
  cameraRaw: false,
  createdAt: '2026-01-01T00:00:00Z',
}))

const heic = phoneEdit.slice(0, 1)

async function open(...extra: Parameters<typeof api>) {
  const resize = withResizeObserver()
  const calls = api(...extra)
  const app = renderApp('/photos/a')
  const dialog = await viewer()
  return { ...app, calls, dialog, laidOut: () => act(resize) }
}
/** The original of the viewer, which the comparison shows too. */
const load = async () => {
  await waitFor(() => expect(document.querySelector('img[data-viewer-original]')).toBeTruthy())
  fireEvent.load(document.querySelector('img[data-viewer-original]') ?? document.body)
  await act(() => new Promise((resolve) => setTimeout(resolve)))
}
const comparison = () => screen.findByRole('dialog', { name: m.viewer_side_by_side_title() })
const pane = (dialog: HTMLElement, name: string) => within(dialog).getByRole('img', { name })
const sources = (of: HTMLElement) => [...of.querySelectorAll('img')].map((image) => image.getAttribute('src'))
const width = (of: HTMLElement) => Number.parseFloat(of.querySelector<HTMLElement>('[style]')?.style.width ?? '')

describe('the comparison with the original', () => {
  it('opens with Shift+O and closes with it, and gives the keys back to the viewer', async () => {
    const { user, dialog } = await open(cropped)
    await load()
    await user.keyboard('{Shift>}O{/Shift}')
    const compared = await comparison()
    expect(sources(pane(compared, m.viewer_original()))).toEqual(['/api/assets/a/preview?unedited=true&v=a-r'])
    expect(sources(pane(compared, m.viewer_edited()))).toEqual([
      '/api/assets/a/thumbnail?v=AAAA',
      '/api/assets/a/preview?v=AAAA',
    ])

    await user.keyboard('{Shift>}O{/Shift}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.viewer_side_by_side_title() })).toBeNull())
    await waitFor(() => expect(document.activeElement === dialog).toBe(true))
  })

  it('closes with Escape, and the viewer stays', async () => {
    const { user, dialog, router } = await open(cropped)
    await load()
    await user.keyboard('{Shift>}O{/Shift}')
    await comparison()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.viewer_side_by_side_title() })).toBeNull())
    expect(router.state.location.pathname).toBe('/photos/a')
    await waitFor(() => expect(document.activeElement === dialog).toBe(true))
  })

  it('opens from the menu, which names its key', async () => {
    const { user, dialog } = await open(cropped)
    await load()
    await user.click(within(dialog).getByRole('button', { name: m.menu_more() }))
    const entry = await screen.findByRole('menuitem', { name: m.viewer_side_by_side() })
    expect(entry.getAttribute('aria-keyshortcuts')).toBe('Shift+O')
    await user.click(entry)
    expect(await comparison()).toBeTruthy()
  })

  it('zooms both to the same part at the same size, and back to whole', async () => {
    const { user, laidOut } = await open(cropped)
    await load()
    await user.keyboard('{Shift>}O{/Shift}')
    const compared = await comparison()
    laidOut()
    const [original, edit] = [pane(compared, m.viewer_original()), pane(compared, m.viewer_edited())]
    expect(width(original)).toBeCloseTo(width(edit))

    await user.keyboard('+')
    // The crop is half as wide as the photo.
    expect(width(original)).toBeCloseTo(2 * width(edit))
    expect(within(compared).getByRole('button', { name: m.zoom_reset() }).textContent).toBe('133 %')
    fireEvent.wheel(original, { deltaY: -100, clientX: 200, clientY: 200 })
    expect(width(original)).toBeCloseTo(2 * width(edit))

    await user.keyboard('z')
    expect(width(original)).toBeCloseTo(width(edit))
    expect(within(compared).getByRole('button', { name: m.zoom_reset() }).textContent).toBe(m.zoom_fit())
    const whole = width(edit)
    await user.keyboard('z')
    // Every pixel shows sooner, but it goes to twice the size at least.
    expect(width(edit)).toBeCloseTo(2 * whole)
    expect(within(compared).getByRole('button', { name: m.zoom_reset() }).textContent).toBe('133 %')
  })

  it('gives stars and takes them away as the viewer does, without a change of the zoom', async () => {
    const { user, calls, laidOut } = await open(cropped, {
      'POST /api/assets/labels': () => json(200, [{ assetId: 'a', rating: 2, keywords: [] }]),
    })
    await load()
    await user.keyboard('{Shift>}O{/Shift}')
    const edit = pane(await comparison(), m.viewer_edited())
    laidOut()
    await user.keyboard('+')
    const zoomed = width(edit)
    await user.keyboard('04')
    await waitFor(() =>
      expect(commandsIn(calls)).toEqual([
        { type: 'setRating', assetIds: ['a'], rating: null },
        { type: 'setRating', assetIds: ['a'], rating: 4 },
      ]),
    )
    expect(width(edit)).toBe(zoomed)
  })

  it('waits for the original beside the edited photo, and says when there is none', async () => {
    const { user } = await open(
      null,
      { 'GET /api/assets/a/resources/a-1/preview': () => apiError(404, 'rendition_unavailable') },
      { resources: phoneEdit },
    )
    await user.keyboard('{Shift>}O{/Shift}')
    const compared = await comparison()
    expect(pane(compared, m.viewer_edited())).toBeTruthy()
    expect(within(compared).queryByRole('img', { name: m.viewer_original() })).toBeNull()
    expect(await within(compared).findByRole('alert')).toHaveProperty('textContent', m.viewer_original_unshowable())
  })

  it('tries again to show an original that failed', async () => {
    let answer = () => apiError(404, 'rendition_unavailable')
    const { user } = await open(
      null,
      { 'GET /api/assets/a/resources/a-1/preview': () => answer() },
      { resources: phoneEdit },
    )
    await user.keyboard('{Shift>}O{/Shift}')
    await within(await comparison()).findByRole('alert')
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.viewer_side_by_side_title() })).toBeNull())

    answer = () => empty()
    await user.keyboard('{Shift>}O{/Shift}')
    await load()
    expect(sources(pane(await comparison(), m.viewer_original()))).toEqual(['/api/assets/a/resources/a-1/preview'])
  })

  it.each([true, false])('shows a HEIC as the JPEG of the server up close, if it makes one: %s', async (makes) => {
    vi.mocked(readsHeic).mockResolvedValue(false)
    const { user, laidOut } = await open(
      cropped,
      {
        'GET /api/assets/a/preview?unedited=true&v=a-1': () => empty(),
        'GET /api/assets/a/unedited?v=a-1': () => (makes ? empty() : apiError(404, 'rendition_unavailable')),
      },
      { resources: heic },
    )
    await load()
    await user.keyboard('{Shift>}O{/Shift}')
    const compared = await comparison()
    laidOut()
    await user.keyboard('+++')
    const original = pane(compared, m.viewer_original())
    if (makes) await waitFor(() => expect(sources(original)).toContain('/api/assets/a/unedited?v=a-1'))
    else await waitFor(() => expect(original.textContent).toBe(m.zoom_full_failed()))
  })

  it('says of a photo without an edit that it is the original', async () => {
    const { user, dialog } = await open()
    await user.keyboard('{Shift>}O{/Shift}')
    expect(await within(dialog).findByText(m.viewer_original_same())).toBeTruthy()
    expect(screen.queryByRole('dialog', { name: m.viewer_side_by_side_title() })).toBeNull()
  })
})
