import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { formatBytes } from '@/lib/format'
import { uploads } from '@/lib/upload'
import { m } from '@/paraglide/messages'
import { albumOf } from '@/test/albums'
import { applied, commandOf, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  uploads.cancelAll()
  uploads.clearFinished()
  localStorage.clear()
  restoreWidth()
  vi.unstubAllGlobals()
})

/**
 * Plain uploads answer from `answers` by file name, once `after` settles when given; an unknown name never answers.
 * Lists every request.
 */
function stubUploads(answers: Record<string, { status: number; body: unknown; after?: Promise<void> }>) {
  const requests: string[] = []
  class FakeXhr extends EventTarget {
    readonly upload = new EventTarget()
    status = 0
    responseText = ''
    open(method: string, url: string) {
      requests.push(`${method} ${url}`)
    }
    setRequestHeader() {}
    getResponseHeader() {
      return null
    }
    send(body: File | null) {
      const answer = body ? answers[body.name] : undefined
      if (!answer) return
      void (answer.after ?? Promise.resolve()).then(() =>
        setTimeout(() => {
          this.status = answer.status
          this.responseText = JSON.stringify(answer.body)
          this.dispatchEvent(new Event('load'))
        }, 0),
      )
    }
    abort() {
      this.dispatchEvent(new Event('abort'))
    }
  }
  vi.stubGlobal('XMLHttpRequest', FakeXhr)
  return requests
}

function photosApi(handlers: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/timeline/buckets?scope=all': () => json(200, []),
    'POST /api/uploads/check': () => json(200, { items: [{ localId: 'web', role: 'photo', found: null }] }),
    ...handlers,
  })
}

const lake = albumOf({
  id: '01890a5d-ac96-774b-bcce-b302099a8100',
  name: 'Lake',
  createdAt: '2026-02-01T00:00:00Z',
})

const photo = (name: string) => new File([new Uint8Array(8)], name, { type: 'image/jpeg' })

describe('uploading from the Photos page', () => {
  it('uploads picked files, lists how each went and refreshes the timeline', async () => {
    const calls = photosApi()
    stubUploads({
      'a.jpg': { status: 201, body: { assetId: 'A', outcome: 'created' } },
      'b.jpg': { status: 200, body: { assetId: 'B', outcome: 'alreadyPresent' } },
      'c.jpg': { status: 415, body: { error: 'unsupported_media', message: 'no' } },
    })
    const { user } = renderApp('/')
    await screen.findByRole('button', { name: m.upload_add() })
    const input = document.querySelector('input[type="file"]')
    if (!(input instanceof HTMLInputElement)) throw new Error('no file input')

    await user.upload(input, [photo('a.jpg'), photo('b.jpg'), photo('c.jpg')])

    const panel = await screen.findByRole('dialog')
    await waitFor(() => expect(within(panel).getByText(m.upload_added())).toBeTruthy())
    expect(within(panel).getByText(m.upload_present())).toBeTruthy()
    expect(within(panel).getByText(m.error_unsupported_media())).toBeTruthy()
    expect(
      within(panel).getByText(
        [
          m.upload_summary({ finished: '2', total: '3' }),
          m.upload_summary_present({ count: '1' }),
          m.upload_summary_failed({ count: '1' }),
        ].join(' · '),
      ),
    ).toBeTruthy()

    const buckets = () => calls.filter((call) => call.path === '/api/timeline/buckets?scope=all').length
    expect(buckets()).toBe(1)
    await waitFor(() => expect(buckets()).toBe(2))

    await user.click(within(panel).getByRole('button', { name: m.upload_clear() }))
    expect(within(panel).queryByText('a.jpg')).toBeNull()
    expect(within(panel).getByText('c.jpg')).toBeTruthy()
  })

  it('offers in the context menu of an upload what its buttons do, and the picker in that of Photos', async () => {
    photosApi()
    stubUploads({
      'a.jpg': { status: 201, body: { assetId: 'A', outcome: 'created' } },
      'c.jpg': { status: 415, body: { error: 'unsupported_media', message: 'no' } },
    })
    const { user } = renderApp('/')
    await user.pointer({ keys: '[MouseRight]', target: await screen.findByRole('link', { name: m.nav_photos() }) })
    const input = document.querySelector('[data-slot="sidebar"] input[type="file"]')
    if (!(input instanceof HTMLInputElement)) throw new Error('no file input')
    const choose = vi.spyOn(input, 'click')
    await user.click(await screen.findByRole('menuitem', { name: m.upload_choose_files() }))
    expect(choose).toHaveBeenCalled()

    await user.upload(input, [photo('a.jpg'), photo('c.jpg')])
    const panel = await screen.findByRole('dialog')
    await within(panel).findByText(m.error_unsupported_media())
    await within(panel).findByText(m.upload_added())
    // Nothing is left to do with one that is done.
    expect(fireEvent.contextMenu(within(panel).getByText('a.jpg'))).toBe(true)
    await user.pointer({ keys: '[MouseRight]', target: within(panel).getByText('c.jpg') })
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual([
      m.upload_retry(),
      m.upload_remove(),
    ])
    await user.click(screen.getByRole('menuitem', { name: m.upload_remove() }))
    await waitFor(() => expect(within(panel).queryByText('c.jpg')).toBeNull())
    expect(within(panel).getByText('a.jpg')).toBeTruthy()
  })

  it('uploads the photos and videos of a picked folder and says what it left out', async () => {
    photosApi()
    stubUploads({
      'a.jpg': { status: 201, body: { assetId: 'A', outcome: 'created' } },
      'b.mov': { status: 201, body: { assetId: 'B', outcome: 'created' } },
    })
    const { user } = renderApp('/')
    await user.click(await screen.findByRole('button', { name: m.upload_add() }))
    const inputs = screen.getByRole('banner').querySelectorAll('input[type="file"]')
    const folder = inputs[1]
    if (!(folder instanceof HTMLInputElement)) throw new Error('no folder input')
    expect(folder.webkitdirectory).toBe(true)
    const choose = vi.spyOn(folder, 'click')
    await user.click(await screen.findByRole('menuitem', { name: m.upload_choose_folder() }))
    expect(choose).toHaveBeenCalled()

    const inFolder = (file: File, path: string) => Object.defineProperty(file, 'webkitRelativePath', { value: path })
    await user.upload(folder, [
      inFolder(photo('a.jpg'), 'trip/a.jpg'),
      inFolder(new File([new Uint8Array(8)], 'b.mov', { type: 'video/quicktime' }), 'trip/beach/b.mov'),
      inFolder(new File(['x'], 'notes.txt', { type: 'text/plain' }), 'trip/notes.txt'),
      inFolder(new File(['x'], '.DS_Store'), 'trip/.DS_Store'),
    ])

    expect(await screen.findByText(m.upload_folder_skipped({ count: 1, shown: '1' }))).toBeTruthy()
    const panel = await screen.findByRole('dialog')
    await waitFor(() => expect(within(panel).getAllByText(m.upload_added())).toHaveLength(2))
    expect(within(panel).getByText('a.jpg')).toBeTruthy()
    expect(within(panel).getByText('b.mov')).toBeTruthy()
    expect(within(panel).queryByText('notes.txt')).toBeNull()
  })

  it('shows a running upload with its progress and asks before the tab closes', async () => {
    photosApi()
    stubUploads({})
    const { user } = renderApp('/')
    await screen.findByRole('button', { name: m.upload_add() })
    const input = document.querySelector('input[type="file"]')
    if (!(input instanceof HTMLInputElement)) throw new Error('no file input')

    await user.upload(input, [photo('a.jpg')])

    const panel = await screen.findByRole('dialog')
    await waitFor(() =>
      expect(within(panel).getByText(m.upload_uploading({ sent: formatBytes(0), size: formatBytes(8) }))).toBeTruthy(),
    )
    const leaving = new Event('beforeunload', { cancelable: true })
    window.dispatchEvent(leaving)
    expect(leaving.defaultPrevented).toBe(true)

    await user.click(within(panel).getByRole('button', { name: m.upload_cancel() }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    const left = new Event('beforeunload', { cancelable: true })
    window.dispatchEvent(left)
    expect(left.defaultPrevented).toBe(false)
  })

  it('offers to continue uploads an earlier page left unfinished, or to discard them', async () => {
    const big = { key: 'big.mov|200000000|1', name: 'big.mov', size: 200_000_000, location: '/api/uploads/u1' }
    const saved = { ...big, offset: 50_000_000, savedAt: Date.now() }
    localStorage.setItem(`elea.uploads.${me.id}`, JSON.stringify([saved]))
    localStorage.setItem('elea.uploads.someone-else', JSON.stringify([{ ...saved, name: 'theirs.mov' }]))
    photosApi()
    const requests = stubUploads({})
    const { user } = renderApp('/')

    const panel = await screen.findByRole('dialog')
    const notice = within(panel).getByRole('region', { name: m.upload_interrupted_title() })
    expect(within(notice).getByText('big.mov')).toBeTruthy()
    expect(
      within(notice).getByText(m.upload_uploading({ sent: formatBytes(50_000_000), size: formatBytes(200_000_000) })),
    ).toBeTruthy()
    expect(within(notice).getByRole('button', { name: m.upload_choose_files() })).toBeTruthy()
    expect(screen.queryByText('theirs.mov')).toBeNull()

    await user.click(within(notice).getByRole('button', { name: m.upload_interrupted_discard() }))

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(requests).toEqual(['DELETE /api/uploads/u1'])
    expect(localStorage.getItem(`elea.uploads.${me.id}`)).toBeNull()
    expect(screen.queryByRole('button', { name: new RegExp(m.upload_title()) })).toBeNull()
  })

  it('shows an overlay while files are dragged over the page', async () => {
    photosApi()
    renderApp('/')
    await screen.findByRole('button', { name: m.upload_add() })
    const dataTransfer = { types: ['Files'], items: [], dropEffect: 'none' }

    fireEvent.dragEnter(window, { dataTransfer })
    expect(await screen.findByText(m.upload_drop_title())).toBeTruthy()
    fireEvent.dragLeave(window, { dataTransfer })
    await waitFor(() => expect(screen.queryByText(m.upload_drop_title())).toBeNull())

    fireEvent.dragEnter(window, { dataTransfer: { types: ['text/plain'], items: [] } })
    expect(screen.queryByText(m.upload_drop_title())).toBeNull()
  })

  it('uploads dropped files and the photos in dropped folders', async () => {
    photosApi()
    stubUploads({
      'a.jpg': { status: 201, body: { assetId: 'A', outcome: 'created' } },
      'b.jpg': { status: 201, body: { assetId: 'B', outcome: 'created' } },
    })
    renderApp('/')
    await screen.findByRole('button', { name: m.upload_add() })
    const entry = (path: string, file: File) => ({
      name: file.name,
      fullPath: path,
      isFile: true,
      isDirectory: false,
      file: (found: (file: File) => void) => found(file),
    })
    const folder = {
      name: 'trip',
      fullPath: '/trip',
      isFile: false,
      isDirectory: true,
      createReader: () => {
        let read = false
        return {
          readEntries: (found: (entries: unknown[]) => void) => {
            found(read ? [] : [entry('/trip/b.jpg', photo('b.jpg'))])
            read = true
          },
        }
      },
    }
    const items = [
      { kind: 'file', getAsFile: () => photo('a.jpg'), webkitGetAsEntry: () => null },
      { kind: 'file', getAsFile: () => null, webkitGetAsEntry: () => folder },
    ]

    fireEvent.drop(window, { dataTransfer: { types: ['Files'], items } })

    const panel = await screen.findByRole('dialog')
    await waitFor(() => expect(within(panel).getAllByText(m.upload_added())).toHaveLength(2))
    expect(within(panel).getByText('a.jpg')).toBeTruthy()
    expect(within(panel).getByText('b.jpg')).toBeTruthy()
  })

  it('uploads files dropped on an album in the sidebar into it, adding them in one command', async () => {
    const calls = photosApi({ 'GET /api/albums': () => json(200, [lake]), 'POST /api/commands': applied })
    const requests = stubUploads({
      'a.jpg': { status: 201, body: { assetId: 'A', outcome: 'created' } },
      'b.jpg': { status: 200, body: { assetId: 'B', outcome: 'alreadyPresent' } },
    })
    renderApp('/')
    const album = await screen.findByRole('link', { name: lake.name })
    const dataTransfer = {
      types: ['Files'],
      items: ['a.jpg', 'b.jpg'].map((name) => ({
        kind: 'file',
        getAsFile: () => photo(name),
        webkitGetAsEntry: () => null,
      })),
      dropEffect: 'none',
    }

    fireEvent.dragEnter(album, { dataTransfer })
    expect(album.classList).toContain('ring-2')
    fireEvent.drop(album, { dataTransfer })

    expect(await screen.findByText(m.album_added({ album: lake.name }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'addToAlbum', albumId: lake.id, assetIds: ['A', 'B'] }])
    expect(requests).toEqual(['POST /api/uploads', 'POST /api/uploads'])
    expect(calls.some((call) => call.path === '/api/uploads/check')).toBe(false)
    expect(album.classList).not.toContain('ring-2')
  })

  it('adds every file dropped on an album even when the finished ones are cleared from the list meanwhile', async () => {
    const calls = photosApi({ 'GET /api/albums': () => json(200, [lake]), 'POST /api/commands': applied })
    let release = () => {}
    const later = new Promise<void>((resolve) => {
      release = resolve
    })
    stubUploads({
      'a.jpg': { status: 201, body: { assetId: 'A', outcome: 'created' } },
      'b.jpg': { status: 201, body: { assetId: 'B', outcome: 'created' }, after: later },
    })
    const { user } = renderApp('/')
    const items = ['a.jpg', 'b.jpg'].map((name) => ({
      kind: 'file',
      getAsFile: () => photo(name),
      webkitGetAsEntry: () => null,
    }))

    fireEvent.drop(await screen.findByRole('link', { name: lake.name }), {
      dataTransfer: { types: ['Files'], items, dropEffect: 'none' },
    })
    const panel = await screen.findByRole('dialog')
    await waitFor(() => expect(within(panel).getByText(m.upload_added())).toBeTruthy())
    await user.click(within(panel).getByRole('button', { name: m.upload_clear() }))
    expect(within(panel).queryByText('a.jpg')).toBeNull()
    release()

    expect(await screen.findByText(m.album_added({ album: lake.name }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([{ type: 'addToAlbum', albumId: lake.id, assetIds: ['A', 'B'] }])
  })

  it('adds the dropped files to the album when one of them is in the trash, and says so', async () => {
    const calls = photosApi({
      'GET /api/albums': () => json(200, [lake]),
      'POST /api/commands': (call) => {
        const command = commandOf(call).command
        return 'assetIds' in command && command.assetIds.includes('X')
          ? json(409, { error: 'asset_trashed', message: 'in the trash', assetIds: ['X'] })
          : applied(call)
      },
    })
    stubUploads({
      'x.jpg': { status: 200, body: { assetId: 'X', outcome: 'alreadyPresent' } },
      'y.jpg': { status: 201, body: { assetId: 'Y', outcome: 'created' } },
    })
    renderApp('/')
    const items = ['x.jpg', 'y.jpg'].map((name) => ({
      kind: 'file',
      getAsFile: () => photo(name),
      webkitGetAsEntry: () => null,
    }))

    fireEvent.drop(await screen.findByRole('link', { name: lake.name }), {
      dataTransfer: { types: ['Files'], items, dropEffect: 'none' },
    })

    expect(await screen.findByText(m.album_trashed({ count: 1, shown: '1', album: lake.name }))).toBeTruthy()
    expect(screen.getByText(m.album_added({ album: lake.name }))).toBeTruthy()
    expect(screen.queryByText(m.error_asset_trashed())).toBeNull()
    expect(commandsIn(calls)).toEqual([
      { type: 'addToAlbum', albumId: lake.id, assetIds: ['X', 'Y'] },
      { type: 'addToAlbum', albumId: lake.id, assetIds: ['Y'] },
    ])
  })

  it('says on an album page that dropped files go into the album', async () => {
    photosApi({
      'GET /api/albums': () => json(200, [lake]),
      [`GET /api/albums/${lake.id}/assets?offset=0&limit=200`]: () => json(200, { items: [], hasMore: false }),
    })
    renderApp(`/albums/${lake.id}`)
    await screen.findByRole('heading', { level: 2, name: lake.name })

    fireEvent.dragEnter(window, { dataTransfer: { types: ['Files'], items: [], dropEffect: 'none' } })

    expect(await screen.findByText(m.album_drop_title({ album: lake.name }))).toBeTruthy()
  })

  it('offers no upload button on pages that take none', async () => {
    photosApi({
      'GET /api/server': () => json(200, { version: '0.1.0', needsSetup: false, passkeys: false }),
      'GET /api/devices': () => json(200, []),
      'GET /api/me/deleted-files': () => json(200, { count: 0 }),
      'GET /api/exports': () => json(200, []),
      'GET /api/me/notice-settings': () => json(200, { trashed: true }),
      'GET /api/me/sign-in-methods': () => json(200, { password: true, identities: [] }),
      'GET /api/auth/oidc/providers': () => json(200, []),
    })
    renderApp('/account')
    await screen.findByRole('heading', { name: m.nav_account() })
    expect(screen.queryByRole('button', { name: m.upload_add() })).toBeNull()
  })
})
