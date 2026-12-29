import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { PublicAlbum, PublicAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { renderApp } from '@/test/app'
import { withLayoutWidth } from '@/test/timeline'
import { fakeXhr } from '@/test/xhr'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  restoreWidth()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  localStorage.clear()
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
    expect(within(viewer).queryByRole('link', { name: m.viewer_download_menu() })).toBeNull()
    // Who is in a photo is not for visitors.
    expect(within(viewer).queryByRole('button', { name: m.menu_more() })).toBeNull()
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

  it('offers a download when the link allows it, and waits for the server to make the file', async () => {
    const saved: (string | null)[] = []
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      saved.push(this.getAttribute('href'))
    })
    const file = `${BASE}/assets/c/original`
    const answers = [apiError(404, 'not_ready')]
    linkApi(() => json(200, { ...summer, allowDownloads: true }), {
      [`GET ${file}`]: () => answers.shift() ?? new Response('x', { status: 206 }),
    })
    renderApp(`/s/${TOKEN}/c`)

    const download = await within(await screen.findByRole('dialog')).findByRole('link', {
      name: m.viewer_download_menu(),
    })
    expect(download.getAttribute('href')).toBe(file)
    expect(download.hasAttribute('download')).toBe(true)
    expect(fireEvent.click(download), 'not to a page with an error').toBe(false)
    await waitFor(() => expect(saved).toEqual([file]), { timeout: 2_000 })
  })
})

describe('a link through which guests add', () => {
  const adding = { keptDays: 60, maxFileBytes: 1000 }
  const party: PublicAlbum = { ...summer, adding }
  const letterbox: PublicAlbum = { title: 'Wedding', assetCount: null, allowDownloads: false, adding }
  const BATCH = '01890a5d-ac96-774b-bcce-b302099a8400'
  const FILES = `${BASE}/batches/${BATCH}/files`
  const batches = { [`POST ${BASE}/batches`]: () => json(201, { id: BATCH }) }
  const photo = (name: string, size = 10) => new File([new Uint8Array(size)], name, { type: 'image/jpeg' })
  /** What the server answers for one file that arrives. */
  const arrival = (id: string) => [
    { status: 201, headers: { Location: `${FILES}/${id}`, 'Upload-Offset': '0' } },
    { status: 200, body: { bytes: 10 } },
  ]
  const refusal = (status: number, error: string) => ({ status, body: { error, message: `test: ${error}` } })

  const picker = () => {
    const input = document.querySelector<HTMLInputElement>('input[type="file"]')
    if (!input) throw new Error('nowhere to choose files')
    return input
  }
  async function sendAs(user: ReturnType<typeof renderApp>['user'], name: string, ...files: File[]) {
    await user.upload(picker(), files)
    await user.type(screen.getByLabelText(m.guest_name_label()), name)
    await user.click(
      screen.getByRole('button', { name: m.guest_send({ count: files.length, shown: `${files.length}` }) }),
    )
  }

  it('only takes photos where the album is not shown, and sends them under the name given', async () => {
    const calls = mockApi({ [`GET ${BASE}`]: () => json(200, letterbox), ...batches })
    const sent = fakeXhr([...arrival('u1')])
    const { user } = renderApp(`/s/${TOKEN}`)
    expect(await heading('Wedding')).toBeTruthy()
    expect(screen.getByText(m.guest_metadata())).toBeTruthy()

    await user.upload(picker(), [photo('a b.jpg')])
    expect(calls.map((call) => call.method)).toEqual(['GET'])
    await user.click(screen.getByRole('button', { name: m.guest_send({ count: 1, shown: '1' }) }))
    expect(screen.getByText(m.guest_name_missing())).toBeTruthy()
    expect(document.activeElement).toBe(screen.getByLabelText(m.guest_name_label()))

    await user.type(screen.getByLabelText(m.guest_name_label()), '  Lena {Enter}')
    expect(await screen.findByText(m.guest_arrived({ count: 1, shown: '1' }))).toBeTruthy()
    expect(screen.getByText(m.guest_next({ days: 60 }))).toBeTruthy()
    expect(calls.find((call) => call.method === 'POST')?.body).toEqual({ name: 'Lena' })
    expect(sent.map(({ method, url }) => [method, url])).toEqual([
      ['POST', FILES],
      ['PATCH', `${FILES}/u1`],
    ])
    expect(sent[0]?.headers).toMatchObject({ 'Elea-Filename': 'a%20b.jpg', 'Upload-Length': '10' })
    expect(sent[0]?.headers).not.toHaveProperty('Elea-Resource-Role')
    // Nothing can be taken back any more, and the name is there for the next ones.
    expect(screen.queryByRole('button', { name: m.guest_remove({ name: 'a b.jpg' }) })).toBeNull()
    await user.upload(picker(), [photo('b.jpg')])
    expect(screen.getByLabelText(m.guest_name_label())).toHaveProperty('value', '  Lena ')
  })

  it('says why a file cannot be sent, and lets the guest take one off the list', async () => {
    mockApi({ [`GET ${BASE}`]: () => json(200, letterbox) })
    const { user } = renderApp(`/s/${TOKEN}`)
    await heading('Wedding')
    await user.upload(picker(), [photo('large.jpg', 1001), photo('ok.jpg')])

    expect(screen.getByText(m.error_payload_too_large())).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.guest_remove({ name: 'ok.jpg' }) }))
    expect(screen.queryByText('ok.jpg')).toBeNull()
    expect(screen.queryByLabelText(m.guest_name_label())).toBeNull()
  })

  it('shows the album first where it is shown, with the form behind a button', async () => {
    linkApi(() => json(200, party))
    const { user } = renderApp(`/s/${TOKEN}`)
    await tile('a')
    const open = screen.getByRole('button', { name: m.guest_add_title() })
    expect(open.getAttribute('aria-expanded')).toBe('false')
    await user.click(open)
    expect(screen.getByRole('button', { name: m.guest_choose() })).toBeTruthy()
    expect(await tile('b')).toBeTruthy()
  })

  it('offers nothing where the link only shows', async () => {
    linkApi(() => json(200, summer))
    renderApp(`/s/${TOKEN}`)
    await tile('a')
    expect(screen.queryByRole('button', { name: m.guest_add_title() })).toBeNull()
    expect(document.querySelector('input[type="file"]')).toBeNull()
  })

  it('goes on with the same file once the password was entered again', async () => {
    let locked = false
    mockApi({
      [`GET ${BASE}`]: () => (locked ? apiError(401, 'link_password_required') : json(200, letterbox)),
      [`POST ${BASE}/unlock`]: () => {
        locked = false
        return empty()
      },
      ...batches,
    })
    const [created, taken] = arrival('u1')
    if (!created || !taken) throw new Error('two answers')
    const sent = fakeXhr([
      created,
      refusal(401, 'link_password_required'),
      { status: 204, headers: { 'Upload-Offset': '4' } },
      taken,
    ])
    const { user } = renderApp(`/s/${TOKEN}`)
    await heading('Wedding')
    locked = true
    await sendAs(user, 'Lena', photo('a.jpg'))

    expect(await heading(m.link_page_locked_title())).toBeTruthy()
    await user.type(screen.getByLabelText(m.link_password()), 'open sesame{Enter}')
    expect(await screen.findByText(m.guest_arrived({ count: 1, shown: '1' }))).toBeTruthy()
    expect(sent.at(-1)).toMatchObject({ url: `${FILES}/u1`, size: 6 })
  })

  it('stops when the owner ends it, and tells what had arrived', async () => {
    let gone = false
    mockApi({
      [`GET ${BASE}`]: () => (gone ? apiError(404, 'link_not_found') : json(200, letterbox)),
      ...batches,
    })
    fakeXhr(arrival('u1'))
    const { user } = renderApp(`/s/${TOKEN}`)
    await heading('Wedding')
    await sendAs(user, 'Lena', photo('a.jpg'))
    await screen.findByText(m.guest_arrived({ count: 1, shown: '1' }))

    gone = true
    fakeXhr([refusal(404, 'link_not_found')])
    await user.upload(picker(), [photo('b.jpg')])
    await user.click(screen.getByRole('button', { name: m.guest_send({ count: 1, shown: '1' }) }))
    expect(await heading(m.link_page_gone_title())).toBeTruthy()
    expect(screen.getByText(m.guest_arrived_anyway({ count: 1, shown: '1' }))).toBeTruthy()
  })

  it('keeps what was chosen while the server cannot be asked again', async () => {
    let answers = true
    mockApi({
      [`GET ${BASE}`]: () => (answers ? json(200, letterbox) : apiError(500, 'internal')),
      [`POST ${BASE}/batches`]: () => apiError(409, 'link_full'),
    })
    const { user } = renderApp(`/s/${TOKEN}`)
    await heading('Wedding')
    answers = false
    await sendAs(user, 'Lena', photo('a.jpg'))

    expect(await screen.findByText(m.error_link_full())).toBeTruthy()
    await new Promise((resolve) => setTimeout(resolve, 50))
    expect(screen.getByText('a.jpg')).toBeTruthy()
    expect(screen.getByRole('button', { name: m.error_retry() })).toBeTruthy()
    expect(screen.queryByText(m.error_title())).toBeNull()
  })

  it('takes nothing more once adding is no longer allowed', async () => {
    let allowed = true
    linkApi(() => json(200, allowed ? party : { ...summer, adding: null }), batches)
    fakeXhr([refusal(403, 'adding_not_allowed')])
    const { user } = renderApp(`/s/${TOKEN}`)
    await user.click(await screen.findByRole('button', { name: m.guest_add_title() }))
    allowed = false
    await sendAs(user, 'Lena', photo('a.jpg'))

    expect(await screen.findByText(m.error_adding_not_allowed())).toBeTruthy()
    await waitFor(() => expect(document.querySelector('input[type="file"]')).toBeNull())
    // The album is still there to look at.
    expect(await tile('a')).toBeTruthy()
  })
})
