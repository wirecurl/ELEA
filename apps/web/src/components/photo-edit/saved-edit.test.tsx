import { QueryClient } from '@tanstack/react-query'
import { act, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, AssetEdit, Command, PhotoEdit, TimelineAsset } from '@/lib/api/schema.gen'
import { drawnEdits } from '@/lib/drawn-edits'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { applied, commandOf, commandsIn, empty, json, mockApi } from '@/test/api'
import { me, renderApp, serverApi, shellApi } from '@/test/app'
import { FakeEventSource } from '@/test/event-source'
import { editorEnvironment, fitted, openEditor, photo, save, viewer } from '@/test/photo-editor'
import { bucket, detail, entry, personal } from '@/test/timeline'

import { drawEdit, type Drawing } from './draw-edit'
import { showEdit, showEdits } from './show-edits'

vi.mock('./draw-edit', () => ({ drawEdit: vi.fn() }))

editorEnvironment()

const drawing = (aspect = 2 / 3): Drawing => ({ picture: new Blob(['jpeg'], { type: 'image/jpeg' }), aspect })
let addresses = 0
beforeEach(() => {
  addresses = 0
  vi.spyOn(URL, 'createObjectURL').mockImplementation(() => `blob:drawn-${++addresses}`)
  vi.spyOn(URL, 'revokeObjectURL').mockReturnValue(undefined)
  vi.mocked(drawEdit).mockReset().mockResolvedValue(drawing())
  return () => expect(drawnEdits().size, 'nothing is held for longer than the app').toBe(0)
})

const other = entry('b', '2024-06', 10, { thumbhash: 'BBBB' })

/** The settings a photo has after a command, as far as these tests give them. */
function settingsAfter(command: Command, before: PhotoEdit | null): PhotoEdit | null {
  if (command.type === 'setPhotoEdit') return command.edit
  if (command.type !== 'turnPhotos') return null
  const { quarterTurns } = before ?? UNEDITED
  return { ...UNEDITED, quarterTurns: (quarterTurns + command.quarterTurns) % 4 }
}

/** A server that takes edits at once and draws them only when a test says so. */
function slowServer(assets: TimelineAsset[] = [photo, other], extra: Partial<Asset> = {}) {
  const edits = new Map<string, AssetEdit>()
  let pictures = new Map(assets.map((asset) => [asset.id, asset]))
  let seq = 0
  const tell = () => {
    const [stream] = FakeEventSource.opened
    if (!stream) throw new Error('no stream yet')
    seq += 1
    act(() => stream.change(seq))
  }
  const calls = mockApi({
    ...shellApi(),
    ...serverApi,
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/assets/a/preview': () => empty(),
    'POST /api/assets/a/fitted': fitted,
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', assets.length)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [...pictures.values()]),
    'POST /api/commands': (call) => {
      const { command } = commandOf(call)
      const ids =
        command.type === 'setPhotoEdit'
          ? [command.assetId]
          : 'assetIds' in command
            ? command.assetIds
            : [...edits.keys()]
      for (const id of ids) {
        const settings = settingsAfter(command, edits.get(id)?.settings ?? null)
        if (settings) edits.set(id, { settings, state: 'pending', rendering: null })
        else edits.delete(id)
      }
      return applied(call)
    },
    ...Object.fromEntries(
      assets.map((asset) => [
        `GET /api/assets/${asset.id}`,
        () => {
          const { thumbhash } = pictures.get(asset.id) ?? asset
          return json(200, detail(asset, { thumbhash, edit: edits.get(asset.id) ?? null, ...extra }))
        },
      ]),
    ),
  })
  /** Ends the drawing of what is pending, and tells the app. */
  const answer = (state: 'ready' | 'failed', thumbhash = 'CCCC') => {
    for (const [id, edit] of edits) edits.set(id, { ...edit, state })
    if (state === 'ready') {
      pictures = new Map(
        [...pictures].map(([id, asset]) => [id, edits.has(id) ? { ...asset, thumbhash, aspectRatio: 0.667 } : asset]),
      )
    }
    tell()
  }
  // The first event only says where the stream begins.
  return { calls, answer, connect: tell }
}

const pictures = (within: Element) => [...within.querySelectorAll('img')].map((image) => image.getAttribute('src'))
const tile = (id: string) => {
  const found = document.querySelector(`[data-asset-id="${id}"]`)
  if (!found) throw new Error(`no tile ${id}`)
  return found
}
const turn = { type: 'turnPhotos', assetIds: ['a'], quarterTurns: 1 }

describe('an edit just made', () => {
  it('shows from saving on until the server’s picture has loaded', async () => {
    const { answer, connect } = slowServer()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    connect()
    await user.keyboard('r')
    let finish: (drawn: Drawing) => void = () => undefined
    vi.mocked(drawEdit).mockReturnValueOnce(new Promise((resolve) => (finish = resolve)))

    await save(user, editor)

    // The editor shows the edit while this browser draws it for the viewer.
    await waitFor(() => expect(drawEdit).toHaveBeenCalledOnce())
    expect(vi.mocked(drawEdit).mock.calls[0]?.[1]).toMatchObject({ quarterTurns: 1 })
    expect(screen.getByRole('dialog', { name: m.edit_title() })).toBeTruthy()
    finish(drawing())
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())

    const dialog = await viewer()
    expect(pictures(dialog)).toContain('blob:drawn-1')
    expect(pictures(dialog)).not.toContain('/api/assets/a/preview?v=AAAA')
    expect(within(dialog).queryByText(m.viewer_edit_pending())).toBeNull()
    await user.keyboard('i')
    expect(await screen.findByText(m.info_edit_ready())).toBeTruthy()

    const loaded: (() => void)[] = []
    const decode = vi
      .spyOn(HTMLImageElement.prototype, 'decode')
      .mockImplementation(() => new Promise((resolve) => loaded.push(resolve)))
    answer('ready')
    await waitFor(() => expect(drawnEdits().size).toBe(0))
    expect(decode).toHaveBeenCalled()
    expect(pictures(dialog)).toContain('blob:drawn-1')
    await act(async () => loaded.forEach((resolve) => resolve()))
    await waitFor(() => expect(pictures(dialog)).toContain('/api/assets/a/preview?v=CCCC'))
    expect(pictures(dialog)).not.toContain('blob:drawn-1')
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:drawn-1')
  })

  it('shows on the tile when the viewer closes at once', async () => {
    const { answer, connect } = slowServer()
    const { user } = renderApp('/photos/a')
    await viewer()
    connect()

    await user.keyboard('r{Escape}')

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    await waitFor(() => expect(pictures(tile('a'))).toContain('blob:drawn-1'))
    expect(pictures(tile('b'))).toEqual(['/api/assets/b/thumbnail?v=BBBB'])
    answer('ready')
    await waitFor(() => expect(pictures(tile('a'))).toContain('/api/assets/a/thumbnail?v=CCCC'))
    expect(drawnEdits().size).toBe(0)
  })

  it('gives way to the next one while the first is still pending', async () => {
    const { calls, answer, connect } = slowServer()
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()
    connect()

    await user.keyboard('r')
    await waitFor(() => expect(pictures(dialog)).toContain('blob:drawn-1'))
    await user.keyboard('r')
    await waitFor(() => expect(pictures(dialog)).toContain('blob:drawn-2'))

    expect(commandsIn(calls)).toEqual([turn, turn])
    expect(vi.mocked(drawEdit).mock.calls.map(([, edit]) => edit.quarterTurns)).toEqual([1, 2])
    expect(pictures(dialog)).not.toContain('blob:drawn-1')
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:drawn-1')
    answer('ready')
    await waitFor(() => expect(pictures(dialog)).toContain('/api/assets/a/preview?v=CCCC'))
  })

  it('shows the photo as it is and says why when the server cannot draw it', async () => {
    const { answer, connect } = slowServer()
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()
    connect()
    await user.keyboard('r')
    await waitFor(() => expect(pictures(dialog)).toContain('blob:drawn-1'))

    answer('failed')

    expect(await screen.findByText(m.edit_not_drawn())).toBeTruthy()
    await waitFor(() => expect(pictures(dialog)).toContain('/api/assets/a/preview?v=AAAA'))
    expect(pictures(dialog)).not.toContain('blob:drawn-1')
    expect(await within(dialog).findByText(m.viewer_edit_failed())).toBeTruthy()
  })

  it('leaves the picture before when this browser cannot draw it either', async () => {
    vi.mocked(drawEdit).mockResolvedValue(undefined)
    slowServer()
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()

    await user.keyboard('r')

    expect(await within(dialog).findByText(m.viewer_edit_pending())).toBeTruthy()
    await waitFor(() => expect(drawEdit).toHaveBeenCalledOnce())
    expect(pictures(dialog)).toContain('/api/assets/a/preview?v=AAAA')
  })

  it('shows what an undo leads back to', async () => {
    slowServer()
    const { user } = renderApp('/photos/a')
    const dialog = await viewer()
    await user.keyboard('r')
    await waitFor(() => expect(pictures(dialog)).toContain('blob:drawn-1'))

    await user.click(await screen.findByRole('button', { name: m.action_undo() }))

    await waitFor(() => expect(pictures(dialog)).toContain('/api/assets/a/preview?v=AAAA'))
    await waitFor(() => expect(drawnEdits().size).toBe(0))
  })
})

describe('drawing edits', () => {
  const pending = (id: string, edit = { ...UNEDITED, quarterTurns: 1 }) =>
    detail(entry(id, '2024-06', 20), { edit: { settings: edit, state: 'pending', rendering: null } })
  const holding = (...assets: Asset[]) => {
    const queryClient = new QueryClient()
    for (const asset of assets) queryClient.setQueryData(['assets', asset.id], asset)
    return queryClient
  }
  const letGo = async () => (await import('@/lib/drawn-edits')).releaseDrawnEdits(drawnEdits())

  it('gives up on one that takes too long', async () => {
    vi.useFakeTimers()
    vi.mocked(drawEdit).mockReturnValue(new Promise(() => undefined))
    const done = vi.fn()

    void showEdit(holding(pending('a')), 'a').then(done)
    await vi.advanceTimersByTimeAsync(2_999)
    expect(done).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1)
    expect(done).toHaveBeenCalledOnce()
    vi.useRealTimers()
  })

  it('does not draw again what it shows already', async () => {
    const queryClient = holding(pending('a'))
    await showEdit(queryClient, 'a')
    await showEdit(queryClient, 'a')

    expect(drawEdit).toHaveBeenCalledOnce()
    await letGo()
  })

  it('draws of many only those on screen, in small and one after the other', async () => {
    const ids = ['a', 'b', 'c', 'd']
    const top: Record<string, number> = { a: 10, b: 200, c: window.innerHeight + 10, d: -500 }
    for (const id of ids) {
      const element = document.createElement('div')
      element.dataset.assetId = id
      element.getBoundingClientRect = () => new DOMRect(0, top[id], 100, 100)
      document.body.append(element)
    }
    let finish: (drawn: Drawing) => void = () => undefined
    vi.mocked(drawEdit).mockReturnValueOnce(new Promise((resolve) => (finish = resolve)))

    await showEdits(holding(...ids.map((id) => pending(id))), ids)

    await vi.waitFor(() => expect(drawEdit).toHaveBeenCalledOnce())
    finish(drawing())
    await vi.waitFor(() => expect([...drawnEdits().keys()]).toEqual(['a', 'b']))
    expect(vi.mocked(drawEdit).mock.calls.map(([asset, , small]) => [asset.id, small])).toEqual([
      ['a', true],
      ['b', true],
    ])
    document.body.replaceChildren()
    await letGo()
  })
})
