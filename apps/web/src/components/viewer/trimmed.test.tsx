import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, AssetTrim } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { applied, apiError, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, serverApi, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

const WHOLE = '/api/assets/v/video?codecs=&whole=true&quality=light'
const part = (id: string) => `/api/assets/v/video?codecs=&trim=${id}&quality=light`

let restoreWidth: () => void
let paused = true

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  paused = true
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockImplementation(async () => {
    paused = false
  })
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(() => {
    paused = true
  })
  vi.spyOn(HTMLMediaElement.prototype, 'paused', 'get').mockImplementation(() => paused)
  vi.spyOn(HTMLMediaElement.prototype, 'readyState', 'get').mockReturnValue(4)
})

afterEach(() => {
  restoreWidth()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const clip = entry('v', '2024-06', 20, { kind: 'video', durationMs: 4_000 })
const trimmed = (extra: Partial<AssetTrim> = {}): AssetTrim => ({
  startMs: 2_000,
  endMs: 6_000,
  state: 'ready',
  renderingId: 'first',
  downloadDelayMs: null,
  ...extra,
})
const pending = trimmed({ state: 'pending', renderingId: null })

async function open(trim: AssetTrim | null, overrides: Parameters<typeof mockApi>[0] = {}) {
  let shown: Partial<Asset> = { trim }
  let seq = 0
  const calls = mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    ...serverApi,
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 1)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [clip]),
    'GET /api/assets/v': () => json(200, detail(clip, shown)),
    'GET /api/assets/v/video': () => new Response('x', { status: 206 }),
    'POST /api/commands': applied,
    ...overrides,
  })
  const app = renderApp('/photos/v')
  await screen.findByRole('button', { name: m.viewer_info() })
  await screen.findByRole('button', { name: m.menu_more() })
  // The first tells how far this page is, the next that there is news.
  const tell = () => act(() => FakeEventSource.opened.at(-1)?.change((seq += 1)))
  tell()
  const player = document.querySelector('video')
  if (!player) throw new Error('no video')
  return {
    ...app,
    calls,
    player,
    /** Another trim, as the server tells of it. */
    show: (next: AssetTrim | null) => {
      shown = { trim: next }
      tell()
    },
  }
}

/** As the browser does once it knows how long the video is, and while it plays. */
const load = (player: HTMLVideoElement) => {
  player.currentTime = 0
  fireEvent.loadedMetadata(player)
}
const reach = (player: HTMLVideoElement, seconds: number) => {
  player.currentTime = seconds
  fireEvent.timeUpdate(player)
}

describe('a trimmed video', () => {
  it('plays from the video of its part, from the beginning to the end', async () => {
    const { player } = await open(trimmed())
    expect(player.getAttribute('src')).toBe(part('first'))
    load(player)
    expect(player.currentTime).toBe(0)
    fireEvent.play(player)
    reach(player, 5)
    expect(player.pause).not.toHaveBeenCalled()
  })

  it('keeps to its part of the whole while the server makes that', async () => {
    const { player } = await open(pending)
    expect(player.getAttribute('src')).toBe(WHOLE)
    load(player)
    expect(player.currentTime).toBe(2)

    await player.play()
    fireEvent.play(player)
    reach(player, 5.9)
    expect(player.pause).not.toHaveBeenCalled()
    reach(player, 6.2)
    expect(player.pause).toHaveBeenCalledTimes(1)
    expect(player.currentTime).toBe(6)

    await player.play()
    fireEvent.play(player)
    expect(player.currentTime, 'played again, it starts over').toBe(2)
    for (const [to, at] of [
      [0.5, 2],
      [9, 6],
      [4, 4],
    ]) {
      player.currentTime = to
      fireEvent.seeking(player)
      expect(player.currentTime).toBe(at)
    }
  })

  it('goes on at the same picture when its part is made, trimmed anew or shown as a whole again', async () => {
    const { player, show } = await open(pending)
    load(player)
    fireEvent.play(player)
    reach(player, 5)

    show(trimmed())
    await waitFor(() => expect(player.getAttribute('src')).toBe(part('first')))
    load(player)
    expect(player.currentTime).toBe(3)
    fireEvent.loadStart(player)
    expect(player.play, 'it was playing').toHaveBeenCalled()
    reach(player, 3.5)

    show(trimmed({ startMs: 5_800, endMs: 9_000, renderingId: 'second' }))
    await waitFor(() => expect(player.getAttribute('src')).toBe(part('second')))
    load(player)
    expect(player.currentTime, 'what it showed was cut away').toBe(0)
    reach(player, 1)

    show(null)
    await waitFor(() => expect(player.getAttribute('src')).toBe('/api/assets/v/video?codecs=&quality=light'))
    load(player)
    expect(player.currentTime).toBeCloseTo(6.8)
  })

  it('does not take the jump back of a new address for a place', async () => {
    const { player, show } = await open(pending)
    load(player)
    reach(player, 5)
    show(trimmed())
    await waitFor(() => expect(player.getAttribute('src')).toBe(part('first')))
    vi.spyOn(HTMLMediaElement.prototype, 'readyState', 'get').mockReturnValue(0)
    reach(player, 0)
    load(player)
    expect(player.currentTime).toBe(3)
  })

  it('is downloaded as shown, also when the server has yet to make the file, or as the original', async () => {
    const saved: string[] = []
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      saved.push(this.getAttribute('href') ?? '')
    })
    const answers = [apiError(404, 'not_ready')]
    const { user } = await open(trimmed(), {
      'GET /api/assets/v/trimmed': () => answers.shift() ?? new Response('x', { status: 206 }),
    })
    await user.click(screen.getByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.viewer_download_menu() }))
    expect(await screen.findByText(m.viewer_download_originals())).toBeTruthy()
    // The menu is still opening, during which a mouse cannot press it.
    fireEvent.click(screen.getByRole('menuitem', { name: m.viewer_download_trimmed() }))
    await waitFor(() => expect(saved).toEqual(['/api/assets/v/trimmed']), { timeout: 2_000 })
  })

  it('is silent under the editor', async () => {
    const { user, player } = await open(trimmed())
    await user.keyboard('e')
    expect(await screen.findByRole('dialog', { name: m.trim_title() })).toBeTruthy()
    expect(vi.mocked(player.pause).mock.contexts).toContain(player)
  })

  it('says in the info what is shown, and shows all of it again', async () => {
    const { user, calls } = await open(trimmed({ state: 'failed', renderingId: null }))
    await user.click(screen.getByRole('button', { name: m.viewer_info() }))
    expect(await screen.findByText(m.info_trim_failed())).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.info_edit_reset() }))
    await waitFor(() => expect(commandsIn(calls)).toEqual([{ type: 'resetVideoTrim', assetIds: ['v'] }]))
    expect(await screen.findByText(m.trim_reset_done())).toBeTruthy()
  })
})

it('cannot be trimmed on a server that does not know how', async () => {
  const { user } = await open(null, {
    'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false, editing: 6 }),
  })
  await user.keyboard('e')
  expect(screen.queryByRole('button', { name: m.action_trim() })).toBeNull()
  expect(screen.queryByRole('dialog', { name: m.trim_title() })).toBeNull()
})
