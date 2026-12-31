import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { AssetEdit, CopyRequest, PhotoVersion, TimelineAsset, UncopiedAsset } from '@/lib/api/schema.gen'
import { forgetChoice, loadChoice } from '@/lib/copies'
import { formatList } from '@/lib/format'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void
let saved: string[]

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  saved = []
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    if (this.hasAttribute('download')) saved.push(this.getAttribute('href') ?? '')
  })
})

afterEach(() => {
  restoreWidth()
  forgetChoice()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const photo = entry('photo', '2024-06', 20)
const live = entry('live', '2024-06', 15, { livePhoto: true })
const video = entry('video', '2024-06', 10, { kind: 'video', durationMs: 4_000 })

type Handlers = Parameters<typeof mockApi>[0]

const done = (total: number, failed: string[] = [], stillThere?: UncopiedAsset[]) =>
  json(200, { total, made: total - failed.length, failed, stillThere })

/** The timeline with all of `assets` picked, and the server making one order of copies. */
async function picked(assets: readonly TimelineAsset[], handlers: Handlers = {}) {
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', assets.length)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, assets),
    ...Object.fromEntries(assets.slice(0, 5).map((it) => [`GET /api/assets/${it.id}`, () => json(200, detail(it))])),
    'POST /api/copies': () => json(201, { id: 'order' }),
    'GET /api/copies/order': () => done(assets.length),
    'DELETE /api/copies/order': () => empty(),
    ...handlers,
  })
  const { user, router } = renderApp('/')
  await waitFor(() => expect(document.querySelector(`[data-asset-id="${assets[0]?.id}"]`)).toBeTruthy())
  await user.keyboard('{Control>}a{/Control}')
  const bar = await screen.findByRole('toolbar', { name: m.selection_label() })
  await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
  await screen.findByRole('menuitem', { name: m.menu_trash() })
  return { calls, user, router }
}

async function opened(assets: readonly TimelineAsset[], handlers: Handlers = {}) {
  const rendered = await picked(assets, handlers)
  await rendered.user.click(await screen.findByRole('menuitem', { name: m.menu_copies({ count: assets.length }) }))
  const dialog = within(await screen.findByRole('dialog', { name: m.copies_title({ count: assets.length }) }))
  const make = () => rendered.user.click(dialog.getByRole('button', { name: m.copies_make({ count: assets.length }) }))
  return { ...rendered, dialog, make }
}

const orders = (calls: readonly ApiCall[]) =>
  calls.filter(({ method, path }) => method === 'POST' && path === '/api/copies').map(({ body }) => body as CopyRequest)
const closed = () => waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

describe('where copies are offered', () => {
  it('is in the menu of a selection and of the viewer', async () => {
    const { user, router } = await picked([photo])
    expect(await screen.findByRole('menuitem', { name: m.menu_copies({ count: 1 }) })).toBeTruthy()

    await user.keyboard('{Escape}')
    await router.navigate({ to: '/photos/$assetId', params: { assetId: 'photo' } })
    const viewer = within(await screen.findByRole('dialog'))
    await user.click(await viewer.findByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_copies({ count: 1 }) }))
    expect(await screen.findByRole('dialog', { name: m.copies_title({ count: 1 }) })).toBeTruthy()
  })

  it('is nowhere with a server that makes none', async () => {
    await picked([photo], {
      'GET /api/server': () => json(200, { version: '0.2.0', needsSetup: false, passkeys: false, editing: 8 }),
    })
    expect(screen.queryByRole('menuitem', { name: m.menu_copies({ count: 1 }) })).toBeNull()
  })

  it('says before that they are too many', async () => {
    const many = Array.from({ length: 501 }, (_, index) => entry(`m${index}`, '2024-06', 20))
    const { calls } = await picked(many)
    const item = await screen.findByRole('menuitem', { name: new RegExp(m.copies_too_many({ shown: '500' })) })
    expect(item.getAttribute('aria-disabled')).toBe('true')
    expect(orders(calls)).toEqual([])
  })
})

describe('the dialog', () => {
  it('asks for small copies without a place and a text, and saves the one that was made', async () => {
    const { calls, make } = await opened([photo])
    await make()
    await closed()

    expect(orders(calls)).toEqual([{ assetIds: ['photo'], longestSide: 2048, keepPlace: false }])
    await waitFor(() => expect(saved).toEqual(['/api/copies/order/files/photo']))
    expect(await screen.findByText(m.copies_done({ count: 1 }))).toBeTruthy()
    // The browser may not get to the end of it.
    expect(calls.some(({ method }) => method === 'DELETE')).toBe(false)
  })

  it('remembers the size and the text, but never that the place was kept', async () => {
    const { calls, dialog, make, user } = await opened([photo, video])
    await user.click(dialog.getByRole('button', { name: m.copies_side_full() }))
    await user.click(dialog.getByRole('switch', { name: m.copies_place() }))
    await user.click(dialog.getByRole('switch', { name: m.copies_text() }))
    await user.type(dialog.getByRole('textbox', { name: m.copies_text_label() }), '  © Anna ')
    await make()
    await closed()
    expect(orders(calls)).toEqual([{ assetIds: ['photo', 'video'], keepPlace: true, text: '© Anna' }])
    await waitFor(() => expect(saved).toEqual(['/api/copies/order/archive']))

    const bar = screen.getByRole('toolbar', { name: m.selection_label() })
    await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_copies({ count: 2 }) }))
    const again = within(await screen.findByRole('dialog', { name: m.copies_title({ count: 2 }) }))
    expect(again.getByRole('button', { name: m.copies_side_full() }).getAttribute('aria-pressed')).toBe('true')
    expect(again.getByRole('switch', { name: m.copies_place() }).getAttribute('aria-checked')).toBe('false')
    const text = again.getByRole('switch', { name: m.copies_text() })
    expect(text.getAttribute('aria-checked')).toBe('false')
    await user.click(text)
    expect(again.getByRole<HTMLInputElement>('textbox', { name: m.copies_text_label() }).value).toBe('© Anna')
  })

  it('says of videos and Live Photos what becomes of them, only when they are there', async () => {
    const { dialog, user } = await opened([photo, live, video])
    expect(dialog.getByText(new RegExp(m.copies_videos_light()))).toBeTruthy()
    expect(dialog.getByText(new RegExp(m.copies_live_photos()))).toBeTruthy()
    expect(dialog.getByText(m.copies_text_hint_videos())).toBeTruthy()
    expect(dialog.getByText(m.copies_names({ count: 3 }))).toBeTruthy()
    // At full size the video comes as it was recorded.
    await user.click(dialog.getByRole('button', { name: m.copies_side_full() }))
    expect(dialog.queryByText(new RegExp(m.copies_videos_light()))).toBeNull()
  })

  it('does not speak of videos to who has none', async () => {
    const { dialog } = await opened([photo])
    expect(dialog.queryByText(new RegExp(m.copies_videos_light()))).toBeNull()
    expect(dialog.queryByText(new RegExp(m.copies_live_photos()))).toBeNull()
    expect(dialog.getByText(m.copies_text_hint())).toBeTruthy()
  })

  it('offers a video its two sizes and no text', async () => {
    const { calls, dialog, make } = await opened([video])
    expect(dialog.queryByRole('switch', { name: m.copies_text() })).toBeNull()
    expect(dialog.queryByRole('button', { name: m.copies_side({ pixels: 4096 }) })).toBeNull()
    expect(dialog.getByRole('button', { name: m.copies_side_light() }).getAttribute('aria-pressed')).toBe('true')
    await make()
    await waitFor(() => expect(orders(calls)).toEqual([{ assetIds: ['video'], longestSide: 2048, keepPlace: false }]))
  })

  it('refuses a text that is missing or too long, and shows when the server cannot draw it', async () => {
    const { calls, dialog, make, user } = await opened([photo], {
      'POST /api/copies': () => apiError(400, 'text_not_drawable'),
    })
    await user.click(dialog.getByRole('switch', { name: m.copies_text() }))
    await make()
    expect(dialog.getByText(m.copies_text_missing())).toBeTruthy()
    const field = dialog.getByRole('textbox', { name: m.copies_text_label() })
    await user.click(field)
    await user.paste('x'.repeat(81))
    await make()
    expect(dialog.getByText(m.copies_text_long({ shown: '80' }))).toBeTruthy()
    expect(orders(calls)).toEqual([])

    await user.clear(field)
    await user.type(field, 'Hello 🌅')
    await make()
    expect(await dialog.findByText(m.error_text_not_drawable())).toBeTruthy()
    expect(field.getAttribute('aria-invalid')).toBe('true')
    await user.type(field, '!')
    expect(dialog.queryByText(m.error_text_not_drawable())).toBeNull()
  })

  it('stays open with the reason when the order is refused', async () => {
    const { dialog, make } = await opened([photo], { 'POST /api/copies': () => apiError(429, 'too_many_copies') })
    await make()
    expect(await dialog.findByText(m.error_too_many_copies())).toBeTruthy()
    expect(saved).toEqual([])
  })
})

describe('photos that are gone before the order', () => {
  it('are counted, with the advice to load the page again', async () => {
    const { dialog, make } = await opened([photo, live, video], {
      'POST /api/copies': () => json(404, { error: 'asset_not_found', message: '', assetIds: ['photo', 'live'] }),
    })
    await make()
    expect(await dialog.findByText(m.error_asset_not_found_among({ count: 2, shown: '2' }))).toBeTruthy()
  })
})

describe('the versions of a photo', () => {
  const turned = (quarterTurns: number) => ({ ...UNEDITED, quarterTurns })
  const print: PhotoVersion = { name: 'Print', edit: turned(1) }
  const wall: PhotoVersion = { name: 'Wall', edit: turned(2) }
  const shows = (settings: AssetEdit['settings']): AssetEdit => ({ settings, state: 'ready', rendering: null })
  const everywhere = (name: string) => m.versions_current({ name })

  /** The dialog for a photo that shows `edit` and has versions. */
  async function choosing(edit: AssetEdit | null, versions: PhotoVersion[], handlers: Handlers = {}) {
    const now = { edit, versions }
    const rendered = await opened([photo], {
      'GET /api/assets/photo': () => json(200, detail(photo, now)),
      'GET /api/assets/photo/preview': () => empty(),
      ...handlers,
    })
    const tiles = within(await screen.findByRole('group', { name: m.versions() }))
    const press = (name: string) => rendered.user.click(tiles.getByRole('button', { name }))
    const pressed = () =>
      tiles.queryAllByRole('button', { pressed: true }).map((tile) => tile.getAttribute('aria-label'))
    const make = (count: number) => rendered.user.click(screen.getByRole('button', { name: m.copies_make({ count }) }))
    return { ...rendered, tiles, press, pressed, make, now }
  }

  it('are ordered in the order of their tiles, each as a file with its number', async () => {
    const scroll = vi.spyOn(HTMLElement.prototype, 'scrollIntoView')
    const { calls, press, pressed, make, tiles } = await choosing(shows(turned(2)), [print, wall], {
      'GET /api/copies/order': () => json(200, { total: 3, made: 3, failed: [] }),
    })
    expect(tiles.getAllByRole('button').map((tile) => tile.getAttribute('aria-label'))).toEqual([
      'Print',
      everywhere('Wall'),
      m.history_original(),
    ])
    expect(pressed()).toEqual([everywhere('Wall')])
    const shown = tiles.getByRole('button', { name: everywhere('Wall') })
    expect(scroll.mock.contexts).toContain(shown)
    await waitFor(() => expect(document.activeElement).toBe(shown))

    await press(m.history_original())
    await press('Print')
    expect(screen.getByRole('dialog', { name: m.copies_title({ count: 3 }) })).toBeTruthy()
    await make(3)
    await closed()

    expect(orders(calls)).toEqual([
      {
        assetIds: ['photo'],
        longestSide: 2048,
        keepPlace: false,
        versions: [{ edit: turned(1) }, { edit: turned(2) }, { edit: UNEDITED }],
      },
    ])
    await waitFor(() => expect(saved).toEqual(['/api/copies/order/archive']))
    expect(await screen.findByText(m.copies_done({ count: 3 }))).toBeTruthy()
  })

  it('are left out of the order of what shows alone, which every server knows', async () => {
    const { calls, press, make } = await choosing(shows(turned(3)), [print])
    await press('Print')
    await press('Print')
    await make(1)
    await closed()
    expect(orders(calls)).toEqual([{ assetIds: ['photo'], longestSide: 2048, keepPlace: false }])
    await waitFor(() => expect(saved).toEqual(['/api/copies/order/files/photo']))
  })

  it('come as a file when there is one, or only one could be made', async () => {
    const { press, make, user } = await choosing(null, [print, wall], {
      'GET /api/copies/order': () => json(200, { total: 2, made: 1, failed: [], failedVersions: [0] }),
    })
    await press(everywhere(m.history_original()))
    await press('Print')
    await press('Wall')
    await make(2)
    await waitFor(() => expect(saved).toEqual(['/api/copies/order/files/photo?version=1']))
    expect(await screen.findByText(m.copies_some({ count: 1, shown: '1' }))).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.copies_again() }))
    expect(saved[1]).toBe(saved[0])
  })

  it('need at least one, and none is made without', async () => {
    const { calls, press, pressed } = await choosing(null, [print])
    await press(everywhere(m.history_original()))
    expect(pressed()).toEqual([])
    const button = screen.getByRole('button', { name: m.copies_make({ count: 0 }) })
    expect(button.hasAttribute('disabled')).toBe(true)
    await press('Print')
    expect(button.hasAttribute('disabled')).toBe(false)
    expect(orders(calls)).toEqual([])
  })

  it('that are gone by now are said to be', async () => {
    const { press, make } = await choosing(null, [print], {
      'POST /api/copies': () => apiError(404, 'version_not_found'),
    })
    await press('Print')
    await make(2)
    expect(await screen.findByText(m.error_version_not_found())).toBeTruthy()
    expect(saved).toEqual([])
    await press('Print')
    expect(screen.queryByText(m.error_version_not_found())).toBeNull()
  })

  it.each([
    ['the photo has none', [photo], { edit: shows(turned(1)) }, 2],
    ['several photos are copied', [photo, live], { versions: [print] }, 2],
    ['the server is older', [photo], { versions: [print] }, 1],
  ])('are not offered when %s', async (_, assets, about, copying) => {
    const { dialog, calls } = await opened(assets, {
      'GET /api/assets/photo': () => json(200, detail(photo, about)),
      'GET /api/server': () =>
        json(200, { version: '0.6.0', needsSetup: false, passkeys: false, editing: 10, copying, linking: 1 }),
    })
    await waitFor(() => expect(calls.some(({ path }) => path === '/api/server')).toBe(true))
    expect(dialog.queryByRole('group', { name: m.versions() })).toBeNull()
  })
})

describe('copies being made', () => {
  it('show how far they are on every page, and the browser asks before it leaves', async () => {
    let made = 1
    const { make, router } = await opened([photo, live, video], {
      'GET /api/copies/order': () => json(200, { total: 3, made, failed: [] }),
    })
    await make()
    const bar = await screen.findByRole('progressbar', { name: m.copies_making({ count: 3 }) })
    await waitFor(() => expect(bar.getAttribute('aria-valuenow')).toBe('33'))
    expect(screen.getByText(m.copies_progress({ made: '1', total: '3' })).getAttribute('aria-hidden')).toBe('true')
    expect(screen.getByText(m.copies_percent({ percent: 25 }))).toBeTruthy()
    const leaves = () => !window.dispatchEvent(new Event('beforeunload', { cancelable: true }))
    expect(leaves()).toBe(true)

    await router.navigate({ to: '/albums' })
    expect(screen.getByRole('progressbar', { name: m.copies_making({ count: 3 }) })).toBeTruthy()
    made = 3
    expect(await screen.findByText(m.copies_done({ count: 3 }))).toBeTruthy()
    expect(saved).toEqual(['/api/copies/order/archive'])
    expect(leaves()).toBe(false)
  })

  it('are gone from the server once the user cancels them', async () => {
    const { calls, make, user } = await opened([photo, live], {
      'GET /api/copies/order': () => json(200, { total: 2, made: 0, failed: [] }),
    })
    await make()
    await closed()
    await screen.findByRole('progressbar')
    await user.click(screen.getByRole('button', { name: m.ui_cancel() }))
    await waitFor(() => expect(calls.at(-1)).toMatchObject({ method: 'DELETE', path: '/api/copies/order' }))
    await waitFor(() => expect(screen.queryByRole('progressbar')).toBeNull())
    expect(saved).toEqual([])
  })

  it('come without those that failed, which are counted', async () => {
    const { make, user } = await opened([photo, live, video], { 'GET /api/copies/order': () => done(3, ['live']) })
    await make()
    expect(await screen.findByText(m.copies_some({ count: 1, shown: '1' }))).toBeTruthy()
    expect(saved).toEqual(['/api/copies/order/archive'])
    await user.click(screen.getByRole('button', { name: m.copies_again() }))
    expect(saved).toEqual(['/api/copies/order/archive', '/api/copies/order/archive'])
  })

  it('name what they lack, with a way to each that is still there', async () => {
    const lacking = ['one', 'two', 'three', 'four'].map((id) => ({ id, name: `${id}.jpg`, trashed: id === 'two' }))
    const many = [...lacking.map(({ id }) => id), 'gone', 'kept'].map((id) => entry(id, '2024-06', 20))
    const { make, router, user } = await opened(many, {
      'GET /api/copies/order': () => done(6, ['one', 'gone', 'two', 'three', 'four'], lacking),
    })
    await make()

    expect(await screen.findByText(m.copies_some({ count: 5, shown: '5' }))).toBeTruthy()
    const more = m.copies_missing_more({ count: 1, shown: '1' })
    expect(screen.getByText(formatList(['one.jpg', 'two.jpg', 'three.jpg', more]))).toBeTruthy()
    const gone = m.copies_missing_gone({ count: 1, shown: '1' })
    expect(screen.getByText(gone)).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.copies_missing_show() }))
    const dialog = within(await screen.findByRole('dialog', { name: m.copies_missing_title() }))
    expect(dialog.getByText(new RegExp(gone))).toBeTruthy()
    expect(dialog.getAllByRole('link').map((link) => link.getAttribute('href'))).toEqual([
      '/photos/one',
      '/trash',
      '/photos/three',
      '/photos/four',
    ])
    expect(within(dialog.getAllByRole('listitem')[1] ?? document.body).getByText(m.hidden_in_trash())).toBeTruthy()
    await user.click(dialog.getByRole('link', { name: 'three.jpg' }))
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/three'))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.copies_missing_title() })).toBeNull())
  })

  it('name nothing of what is gone, also when none could be made', async () => {
    const { make } = await opened([photo, live], { 'GET /api/copies/order': () => done(2, ['photo', 'live']) })
    await make()
    expect(await screen.findByText(m.copies_none({ count: 2 }))).toBeTruthy()
    expect(screen.getByText(m.copies_missing_gone({ count: 2, shown: '2' }))).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.copies_missing_show() })).toBeNull()
  })

  it('say so of a photo that arrived without a name', async () => {
    const nameless = { id: 'photo', name: null, trashed: false }
    const { make } = await opened([photo, live], { 'GET /api/copies/order': () => done(2, ['photo'], [nameless]) })
    await make()
    expect(await screen.findByText(m.copies_missing_unnamed())).toBeTruthy()
  })

  it('come as a file when only one could be made, and not at all when none could', async () => {
    let failed = ['photo']
    const { make, user } = await opened([photo, live], { 'GET /api/copies/order': () => done(2, failed) })
    await make()
    await waitFor(() => expect(saved).toEqual(['/api/copies/order/files/live']))

    failed = ['photo', 'live']
    const bar = screen.getByRole('toolbar', { name: m.selection_label() })
    await user.click(within(bar).getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_copies({ count: 2 }) }))
    await user.click(await screen.findByRole('button', { name: m.copies_make({ count: 2 }) }))
    expect(await screen.findByText(m.copies_none({ count: 2 }))).toBeTruthy()
    expect(saved).toHaveLength(1)
  })

  it.each([
    [400, 'copy_too_large', m.error_copy_too_large],
    [507, 'insufficient_storage', m.error_insufficient_storage],
  ])(
    'that take too much space say so, and only at full size to choose a smaller one: %i',
    async (status, code, text) => {
      const { dialog, make, user } = await opened([photo, live], {
        'GET /api/copies/order': () => apiError(status, code),
      })
      await user.click(dialog.getByRole('button', { name: m.copies_side_full() }))
      await make()
      expect(await screen.findByText(text())).toBeTruthy()
      expect(screen.getByText(m.copies_smaller())).toBeTruthy()
    },
  )

  it('that take too much space at a small size only say so', async () => {
    const { make } = await opened([photo, live], {
      'GET /api/copies/order': () => apiError(507, 'insufficient_storage'),
    })
    await make()
    expect(await screen.findByText(m.error_insufficient_storage())).toBeTruthy()
    expect(screen.queryByText(m.copies_smaller())).toBeNull()
  })

  it('say when the server does not get to the originals, not to choose a smaller size', async () => {
    const { dialog, make, user } = await opened([photo, live], {
      'GET /api/copies/order': () => apiError(507, 'originals_unavailable'),
    })
    await user.click(dialog.getByRole('button', { name: m.copies_side_full() }))
    await make()
    expect(await screen.findByText(m.error_originals_unavailable())).toBeTruthy()
    expect(screen.queryByText(m.copies_smaller())).toBeNull()
  })

  it('end when the user signs out, and what was chosen is forgotten', async () => {
    const { dialog, make, user } = await opened([photo, live], {
      'GET /api/copies/order': () => json(200, { total: 2, made: 0, failed: [] }),
      'DELETE /api/auth/session': () => empty(),
      'GET /api/auth/oidc/providers': () => json(200, []),
    })
    await user.click(dialog.getByRole('button', { name: m.copies_side_full() }))
    await make()
    await closed()
    expect(loadChoice().side).toBe('full')
    await screen.findByRole('progressbar')
    await user.click(screen.getByRole('button', { name: m.user_menu_label() }))
    await user.click(await screen.findByRole('menuitem', { name: m.sign_out() }))
    await waitFor(() => expect(screen.queryByRole('progressbar')).toBeNull())
    expect(saved).toEqual([])
    await waitFor(() => expect(loadChoice()).toEqual({ side: '2048', text: '' }))
  })
})
