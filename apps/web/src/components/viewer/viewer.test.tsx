import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { formatCoordinates, formatWallClock } from '@/lib/format'
import { m } from '@/paraglide/messages'
import { apiError, json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'
import { detail, entry, personal, shared, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const june = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]
const may = [entry('c', '2024-05', 31, { libraryId: shared.id })]

function viewerApi(overrides: Record<string, () => Response> = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/timeline/buckets?scope=all': () =>
      json(200, [
        { month: '2024-06', count: 2 },
        { month: '2024-05', count: 1 },
      ]),
    'GET /api/timeline?scope=all&month=2024-06': () => json(200, june),
    'GET /api/timeline?scope=all&month=2024-05': () => json(200, may),
    'GET /api/assets/a': () => json(200, detail(june[0] ?? entry('a', '2024-06'))),
    'GET /api/assets/b': () => json(200, detail(june[1] ?? entry('b', '2024-06'))),
    'GET /api/assets/c': () =>
      json(
        200,
        detail(may[0] ?? entry('c', '2024-05'), {
          contributor: { id: 'ben', name: 'Ben' },
          camera: { make: 'FUJIFILM', model: 'X-T5', lens: 'XF16-55mmF2.8 R LM WR' },
          location: { latitude: 47.5596, longitude: 7.5886, altitude: null },
          caption: 'Lake',
          resources: [
            ...detail(entry('c', '2024-05')).resources,
            {
              id: 'c-raw',
              role: 'alternatePhoto',
              sha256: 'b'.repeat(64),
              size: 28_000_000,
              originalFilename: 'DSCF0001.RAF',
              mimeType: 'image/x-fujifilm-raf',
              width: 7728,
              height: 5152,
              durationMs: null,
              cameraRaw: true,
              createdAt: '2026-01-01T00:00:00Z',
            },
          ],
        }),
      ),
    ...overrides,
  })
}

const dialog = () => screen.findByRole('dialog')

describe('viewer', () => {
  it('shows a deep-linked asset with its preview', async () => {
    viewerApi()
    renderApp('/photos/b')

    const viewer = await dialog()
    await waitFor(() =>
      expect(viewer.getAttribute('aria-label')).toBe(
        m.viewer_title_dated({ kind: m.tile_photo(), date: formatWallClock('2024-06-10T12:00:00.000000000') }),
      ),
    )
    const sources = [...viewer.querySelectorAll('img')].map((image) => image.getAttribute('src'))
    expect(sources).toEqual(['/api/assets/b/thumbnail', '/api/assets/b/preview'])
  })

  it('moves to the neighbours with the arrow keys and buttons, across months', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    await dialog()
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(false),
    )

    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/c'))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(true),
    )
    await user.click(screen.getByRole('button', { name: m.viewer_previous() }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/a'))
    await waitFor(() =>
      expect(screen.getByRole('button', { name: m.viewer_previous() }).hasAttribute('disabled')).toBe(true),
    )
  })

  it('shows when, where and with what an asset was taken, and its files, with i', async () => {
    viewerApi()
    const { user } = renderApp('/photos/c')
    await dialog()
    await waitFor(() => expect(screen.getByRole('button', { name: m.viewer_download() })).toBeTruthy())

    await user.keyboard('i')
    const info = await screen.findByRole('complementary', { name: m.viewer_info() })

    expect(within(info).getByText(formatWallClock('2024-05-31T12:00:00.000000000'))).toBeTruthy()
    expect(within(info).getByText(`UTC+02:00 · ${m.capture_source_offset()}`)).toBeTruthy()
    expect(within(info).getByText('FUJIFILM X-T5')).toBeTruthy()
    expect(within(info).getByText('XF16-55mmF2.8 R LM WR')).toBeTruthy()
    expect(within(info).getByText(formatCoordinates(47.5596, 7.5886))).toBeTruthy()
    expect(within(info).getByText('Family')).toBeTruthy()
    expect(within(info).getByText(m.info_contributor({ name: 'Ben' }))).toBeTruthy()
    expect(within(info).getByText('Lake')).toBeTruthy()
    const raw = within(info).getByRole('link', { name: m.info_download_file({ name: 'DSCF0001.RAF' }) })
    expect(raw.getAttribute('href')).toBe('/api/assets/c/resources/c-raw/original')
    expect(raw.hasAttribute('download')).toBe(true)
    expect(within(info).getByText(m.role_alternate_photo(), { exact: false })).toBeTruthy()

    await user.keyboard('i')
    await waitFor(() => expect(screen.queryByRole('complementary', { name: m.viewer_info() })).toBeNull())
  })

  it('closes with Escape to the timeline', async () => {
    viewerApi()
    const { router, user } = renderApp('/photos/b')
    await dialog()

    await user.keyboard('{Escape}')

    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('goes back to where the timeline was when opened from it', async () => {
    viewerApi()
    const { router, user } = renderApp('/')
    await waitFor(() => expect(document.querySelector('[data-asset-id="b"]')).toBeTruthy())

    await user.click(document.querySelector<HTMLElement>('[data-asset-id="b"]') ?? document.body)
    await dialog()
    await user.click(screen.getByRole('button', { name: m.ui_close() }))

    await waitFor(() => expect(router.state.location.pathname).toBe('/'))
    expect(router.state.location.state.__TSR_index).toBe(0)
    await waitFor(() => expect(document.activeElement?.getAttribute('data-asset-id')).toBe('b'))
  })

  it('says so when the asset is not visible', async () => {
    viewerApi({ 'GET /api/assets/gone': () => apiError(404, 'asset_not_found') })
    renderApp('/photos/gone')

    const viewer = await dialog()
    expect(await within(viewer).findByText(m.error_asset_not_found())).toBeTruthy()
    expect(within(viewer).getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(true)
  })
})
