import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { PublicAlbum, PublicAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { renderApp } from '@/test/app'
import { withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.unstubAllGlobals()
})

const TOKEN = 'k3J9q0bW6yLx2Pz5Rt8Uv1Hs4Dg7Fj0Ac3Eb6Ni9Ml2'
const BASE = `/api/public/links/${TOKEN}`
const summer: PublicAlbum = { title: 'Summer', assetCount: 3, allowDownloads: false }

const asset = (id: string, day: number): PublicAsset => ({
  id,
  kind: 'image',
  capturedLocal: `2024-05-0${day}T12:00:00`,
  width: 4000,
  height: 3000,
  durationMs: null,
  livePhoto: false,
  thumbhash: null,
})
const assets = [asset('a', 1), asset('b', 2), asset('c', 3)]

function linkApi(album: () => Response, overrides: Record<string, Parameters<typeof mockApi>[0][string]> = {}) {
  return mockApi({
    [`GET ${BASE}`]: album,
    [`GET ${BASE}/assets?offset=0&limit=200`]: () => json(200, { assets, hasMore: false }),
    ...overrides,
  })
}

const onlyPublic = (calls: ApiCall[]) => calls.every((call) => call.path.startsWith(`${BASE}`))
const tile = (id: string) =>
  waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject(new Error(id)))
const heading = (name: string) => screen.findByRole('heading', { level: 1, name })

describe('an album link', () => {
  it('shows the album to a visitor without asking for a session', async () => {
    const calls = linkApi(() => json(200, summer))
    renderApp(`/s/${TOKEN}`)

    expect(await heading('Summer')).toBeTruthy()
    const b = await tile('b')
    await waitFor(() => expect(b.querySelector('img')?.getAttribute('src')).toBe(`${BASE}/assets/b/thumbnail`))
    expect(document.title).toContain('Summer')
    expect(onlyPublic(calls)).toBe(true)
  })

  it('says so when the link does not work', async () => {
    linkApi(() => apiError(404, 'link_not_found'))
    renderApp(`/s/${TOKEN}`)

    expect(await heading(m.link_page_gone_title())).toBeTruthy()
    expect(screen.getByText(m.error_link_not_found())).toBeTruthy()
  })

  it('asks for the password, and tells a wrong one and too many attempts', async () => {
    let unlocked = false
    let attempts = 0
    const calls = linkApi(() => (unlocked ? json(200, summer) : apiError(401, 'link_password_required')), {
      [`POST ${BASE}/unlock`]: () => {
        attempts += 1
        if (attempts === 1) return apiError(401, 'wrong_link_password')
        if (attempts === 2) return apiError(429, 'too_many_attempts')
        unlocked = true
        return empty()
      },
    })
    const { user } = renderApp(`/s/${TOKEN}`)
    expect(await heading(m.link_page_locked_title())).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.link_page_unlock() }))
    expect(await screen.findByText(m.link_page_password_missing())).toBeTruthy()

    const password = screen.getByLabelText(m.link_password())
    await user.type(password, 'not it{Enter}')
    expect(await screen.findByText(m.error_wrong_link_password())).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.link_page_unlock() }))
    expect(await screen.findByText(m.error_too_many_attempts())).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.link_page_unlock() }))
    expect(await heading('Summer')).toBeTruthy()
    await tile('a')
    expect(calls.filter((call) => call.method === 'POST').map((call) => call.body)).toEqual([
      { password: 'not it' },
      { password: 'not it' },
      { password: 'not it' },
    ])
    expect(onlyPublic(calls)).toBe(true)
  })

  it('asks for the password again once the browser no longer holds the grant', async () => {
    linkApi(() => json(200, summer), {
      [`GET ${BASE}/assets?offset=0&limit=200`]: () => apiError(401, 'link_password_required'),
    })
    renderApp(`/s/${TOKEN}`)
    expect(await heading(m.link_page_locked_title())).toBeTruthy()
  })

  it('steps through the album in a viewer that offers no download unless the link allows it', async () => {
    linkApi(() => json(200, summer))
    const { router, user } = renderApp(`/s/${TOKEN}`)

    await user.click(await tile('b'))
    await waitFor(() => expect(router.state.location.pathname).toBe(`/s/${TOKEN}/b`))
    const viewer = await screen.findByRole('dialog')
    expect(within(viewer).queryByRole('link', { name: m.viewer_download() })).toBeNull()
    // Who is in a photo is not for visitors.
    expect(within(viewer).queryByRole('button', { name: m.viewer_names() })).toBeNull()
    expect(within(viewer).queryByRole('button', { name: m.face_add() })).toBeNull()
    expect(viewer.querySelector('[data-viewer-stage] > div > div img')?.getAttribute('src')).toBe(
      `${BASE}/assets/b/thumbnail`,
    )
    // Nor what a photo was before its edit.
    expect(fireEvent.keyDown(viewer, { key: 'o' })).toBe(true)
    expect(viewer.innerHTML).not.toContain('unedited')

    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/s/${TOKEN}/c`))
    expect(screen.getByRole('button', { name: m.viewer_next() }).hasAttribute('disabled')).toBe(true)
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/s/${TOKEN}/b`))
    await user.keyboard('{Escape}')
    await waitFor(() => expect(router.state.location.pathname).toBe(`/s/${TOKEN}`))
  })

  it('offers the original for download when the link allows it', async () => {
    linkApi(() => json(200, { ...summer, allowDownloads: true }))
    renderApp(`/s/${TOKEN}/c`)

    const download = await within(await screen.findByRole('dialog')).findByRole('link', {
      name: m.viewer_download(),
    })
    expect(download.getAttribute('href')).toBe(`${BASE}/assets/c/original`)
    expect(download.hasAttribute('download')).toBe(true)
  })
})
