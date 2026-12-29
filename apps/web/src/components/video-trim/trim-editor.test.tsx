import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, AssetTrim, TrimHistoryEntry } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandOf, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, serverApi, shellApi } from '@/test/app'
import { bucket, detail, entry, personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void
let paused = true

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  paused = true
  vi.spyOn(HTMLMediaElement.prototype, 'play').mockImplementation(async function (this: HTMLMediaElement) {
    paused = false
    fireEvent.play(this)
  })
  vi.spyOn(HTMLMediaElement.prototype, 'pause').mockImplementation(function (this: HTMLMediaElement) {
    if (paused) return
    paused = true
    fireEvent.pause(this)
  })
  vi.spyOn(HTMLMediaElement.prototype, 'paused', 'get').mockImplementation(() => paused)
})

afterEach(() => {
  restoreWidth()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const clip = entry('v', '2024-06', 20, { kind: 'video', durationMs: 10_000 })
const trimmed: AssetTrim = {
  startMs: 2_000,
  endMs: 6_000,
  state: 'ready',
  renderingId: 'part',
  downloadDelayMs: 420,
}

/** Opens the editor over the viewer of a video of `durationMs`. */
async function open({
  trim = null,
  durationMs = 10_000,
  overrides = {},
}: {
  trim?: AssetTrim | null
  durationMs?: number | null
  overrides?: Parameters<typeof mockApi>[0]
} = {}) {
  const shown = detail(clip)
  const asset: Asset = {
    ...shown,
    trim,
    resources: shown.resources.map((resource) => ({ ...resource, role: 'video', durationMs })),
  }
  const calls = mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    ...serverApi,
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 1)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [clip]),
    'GET /api/assets/v': () => json(200, asset),
    'POST /api/commands': applied,
    ...overrides,
  })
  const { user } = renderApp('/photos/v')
  await screen.findByRole('button', { name: m.action_trim() })
  await user.keyboard('e')
  const editor = await screen.findByRole('dialog', { name: m.trim_title() })
  const video = () => {
    const element = editor.querySelector('video')
    if (!element) throw new Error('no video')
    return element
  }
  return {
    user,
    calls,
    editor,
    video,
    button: (name: string) => within(editor).getByRole('button', { name }),
    save: () => user.click(within(editor).getByRole('button', { name: m.ui_save() })),
  }
}

type Editor = Awaited<ReturnType<typeof open>>

const handle = ({ editor }: Editor, name: string) => within(editor).getByRole('slider', { name })
/** From where to where the handles stand, in words. */
const part = (editor: Editor) =>
  [m.trim_start(), m.trim_end()].map((name) => handle(editor, name).getAttribute('aria-valuetext'))
const goTo = ({ video }: Editor, seconds: number) => {
  video().currentTime = seconds
}
const isClosed = () => waitFor(() => expect(screen.queryByRole('dialog', { name: m.trim_title() })).toBeNull())

describe('trimming a video', () => {
  it('shows all of it first, and saves the part between the handles', async () => {
    const editor = await open()
    expect(editor.video().getAttribute('src')).toBe('/api/assets/v/video?codecs=&whole=true&quality=light')
    expect(part(editor)).toEqual(['0:00.0', '0:10.0'])

    act(() => handle(editor, m.trim_start()).focus())
    await editor.user.keyboard('{ArrowRight}{Shift>}{ArrowRight}{/Shift}')
    act(() => handle(editor, m.trim_end()).focus())
    await editor.user.keyboard('{ArrowLeft}')
    expect(part(editor)).toEqual(['0:01.1', '0:09.9'])
    expect(editor.video().currentTime, 'it shows the edge that moved').toBe(9.9)

    await editor.save()
    await isClosed()
    expect(commandsIn(editor.calls)).toEqual([
      { type: 'setVideoTrim', assetId: 'v', trim: { startMs: 1_100, endMs: 9_900 } },
    ])
    expect(await screen.findByText(m.trim_saved())).toBeTruthy()

    await editor.user.click(screen.getByRole('button', { name: m.action_undo() }))
    const [first] = editor.calls.filter(({ path }) => path === '/api/commands')
    await waitFor(() =>
      expect(commandsIn(editor.calls).at(-1)).toEqual({ type: 'undoVideoTrim', commandId: commandOf(first).id }),
    )
  })

  it('takes the edges from where the video is, a second apart at least', async () => {
    const editor = await open()
    goTo(editor, 3.456)
    await editor.user.keyboard('i')
    goTo(editor, 4)
    await editor.user.click(editor.button(m.trim_end_here()))
    expect(part(editor)).toEqual(['0:03.5', '0:04.5'])
    await editor.save()
    await isClosed()
    expect(commandsIn(editor.calls)).toEqual([
      { type: 'setVideoTrim', assetId: 'v', trim: { startMs: 3_456, endMs: 4_456 } },
    ])
  })

  it('plays the part, from its start and no further than its end', async () => {
    const editor = await open({ trim: trimmed })
    goTo(editor, 0)
    await editor.user.keyboard(' ')
    expect(editor.video().currentTime).toBe(2)
    expect(editor.button(m.trim_pause())).toBeTruthy()
    goTo(editor, 6.1)
    fireEvent.timeUpdate(editor.video())
    expect(editor.video().currentTime).toBe(6)
    expect(editor.button(m.trim_play())).toBeTruthy()
  })

  it('goes back and forth between the steps, of which holding a key is one', async () => {
    const editor = await open()
    act(() => handle(editor, m.trim_start()).focus())
    await editor.user.keyboard('{ArrowRight}{ArrowRight}{ArrowRight}')
    goTo(editor, 5)
    await editor.user.keyboard('o')
    expect(part(editor)).toEqual(['0:00.3', '0:05.0'])
    await editor.user.keyboard('{Control>}z{/Control}')
    expect(part(editor)).toEqual(['0:00.3', '0:10.0'])
    await editor.user.click(editor.button(m.edit_undo()))
    expect(part(editor)).toEqual(['0:00.0', '0:10.0'])
    expect(editor.button(m.edit_undo()).getAttribute('aria-disabled')).toBe('true')
    await editor.user.click(editor.button(m.edit_redo()))
    expect(part(editor)).toEqual(['0:00.3', '0:10.0'])
  })

  it('asks before it closes over a change, and not without one', async () => {
    const editor = await open({ trim: trimmed })
    await editor.user.click(editor.button(m.ui_cancel()))
    await isClosed()

    await editor.user.keyboard('e')
    await screen.findByRole('dialog', { name: m.trim_title() })
    act(() => screen.getByRole('slider', { name: m.trim_end() }).focus())
    await editor.user.keyboard('{ArrowRight}{Escape}')
    const question = await screen.findByRole('alertdialog')
    await editor.user.click(within(question).getByRole('button', { name: m.edit_discard() }))
    await isClosed()
    expect(commandsIn(editor.calls)).toEqual([])
  })

  it('shows all of a trimmed one again when that is chosen', async () => {
    const editor = await open({ trim: trimmed })
    expect(within(editor.editor).getByText(m.trim_delay({ seconds: '0.4 sec' }))).toBeTruthy()
    await editor.user.click(editor.button(m.menu_more()))
    fireEvent.click(await screen.findByRole('menuitem', { name: m.info_edit_reset() }))
    expect(part(editor)).toEqual(['0:00.0', '0:10.0'])
    expect(within(editor.editor).queryByText(m.trim_delay({ seconds: '0.4 sec' })), 'of the part saved').toBeNull()
    await editor.save()
    await isClosed()
    expect(commandsIn(editor.calls)).toEqual([{ type: 'resetVideoTrim', assetIds: ['v'] }])
  })

  it('sends nothing for the same part, unless the server failed at it', async () => {
    const same = await open({ trim: trimmed })
    await same.save()
    await isClosed()
    expect(commandsIn(same.calls)).toEqual([])
  })

  it('tries a part again that could not be made', async () => {
    const failed = await open({ trim: { ...trimmed, state: 'failed', renderingId: null } })
    await failed.save()
    await isClosed()
    expect(commandsIn(failed.calls)).toEqual([
      { type: 'setVideoTrim', assetId: 'v', trim: { startMs: 2_000, endMs: 6_000 } },
    ])
  })

  it('stays open with the part when the server refuses it', async () => {
    const editor = await open({ overrides: { 'POST /api/commands': () => apiError(400, 'invalid_trim') } })
    goTo(editor, 5)
    await editor.user.keyboard('o')
    await editor.save()
    expect(await screen.findByText(m.error_invalid_trim())).toBeTruthy()
    expect(part(editor)).toEqual(['0:00.0', '0:05.0'])
  })

  it('says when nobody knows how long the video is', async () => {
    const { editor } = await open({ durationMs: null })
    expect(within(editor).getByText(m.trim_no_length())).toBeTruthy()
    expect(within(editor).queryByRole('button', { name: m.ui_save() })).toBeNull()
  })

  it('goes back to any part it ever had', async () => {
    const at = (day: number) => `2026-12-0${day}T10:00:00Z`
    const entries: TrimHistoryEntry[] = [
      {
        id: 1,
        action: 'trimmed',
        author: { id: 'u', name: 'Anna' },
        createdAt: at(1),
        trim: { startMs: 0, endMs: 3_000 },
        undone: true,
      },
      { id: 2, action: 'reset', author: null, createdAt: at(2), trim: null, undone: false },
      {
        id: 3,
        action: 'trimmed',
        author: { id: 'u', name: 'Anna' },
        createdAt: at(3),
        trim: { startMs: 2_000, endMs: 6_000 },
        undone: false,
      },
    ]
    const editor = await open({
      trim: trimmed,
      overrides: { 'GET /api/assets/v/trims': () => json(200, { entries }) },
    })
    await editor.user.keyboard('h')
    const list = await screen.findByRole('region', { name: m.history_saved() })
    const states = within(list).getAllByRole('button')
    expect(states.map((state) => state.querySelector('.font-medium')?.textContent)).toEqual([
      m.history_trimmed({ start: '0:02.0', end: '0:06.0' }),
      m.history_reset(),
      m.history_trimmed({ start: '0:00.0', end: '0:03.0' }),
      m.history_original(),
    ])
    expect(states.map((state) => state.getAttribute('aria-current'))).toEqual(['true', null, null, null])
    expect(states[1].textContent).toContain(m.history_author_gone())
    fireEvent.click(states[2])
    await waitFor(() => expect(part(editor)).toEqual(['0:00.0', '0:03.0']))
  })
})
