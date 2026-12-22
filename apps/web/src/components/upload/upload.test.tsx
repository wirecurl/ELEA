import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { formatBytes } from '@/lib/format'
import { uploads } from '@/lib/upload'
import { droppedFiles } from '@/lib/upload/dropped'
import { m } from '@/paraglide/messages'
import { json, mockApi } from '@/test/api'
import { me, renderApp } from '@/test/app'
import { personal, withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
})

afterEach(() => {
  uploads.cancelAll()
  uploads.clearFinished()
  restoreWidth()
  vi.unstubAllGlobals()
})

/** Plain uploads answer from `answers` by file name; an unknown name never answers. */
function stubUploads(answers: Record<string, { status: number; body: unknown }>) {
  class FakeXhr extends EventTarget {
    readonly upload = new EventTarget()
    status = 0
    responseText = ''
    open() {}
    setRequestHeader() {}
    getResponseHeader() {
      return null
    }
    send(body: File) {
      const answer = answers[body.name]
      if (!answer) return
      setTimeout(() => {
        this.status = answer.status
        this.responseText = JSON.stringify(answer.body)
        this.dispatchEvent(new Event('load'))
      }, 0)
    }
    abort() {
      this.dispatchEvent(new Event('abort'))
    }
  }
  vi.stubGlobal('XMLHttpRequest', FakeXhr)
}

function photosApi() {
  return mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/libraries/shared/invitations': () => json(200, []),
    'GET /api/timeline/buckets?scope=all': () => json(200, []),
    'GET /api/devices': () => json(200, []),
    'POST /api/uploads/check': () => json(200, { items: [{ localId: 'web', role: 'photo', found: null }] }),
  })
}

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
    await waitFor(() => expect(buckets()).toBe(2), { timeout: 2_000 })

    await user.click(within(panel).getByRole('button', { name: m.upload_clear() }))
    expect(within(panel).queryByText('a.jpg')).toBeNull()
    expect(within(panel).getByText('c.jpg')).toBeTruthy()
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

  it('offers no upload button on pages that take none', async () => {
    photosApi()
    renderApp('/account')
    // The first visit loads the account's code, which takes over a second while the whole check runs at once.
    await screen.findByRole('heading', { name: m.nav_account() }, { timeout: 5000 })
    expect(screen.queryByRole('button', { name: m.upload_add() })).toBeNull()
  })
})

describe('droppedFiles', () => {
  const item = (file: File | null, isDirectory = false, kind = 'file') => ({
    kind,
    getAsFile: () => file,
    webkitGetAsEntry: () => ({ isDirectory }),
  })

  it('takes the files and counts the folders, which it leaves out', () => {
    const a = photo('a.jpg')
    expect(droppedFiles([item(a), item(photo('folder'), true), item(null, false, 'string'), item(null)])).toEqual({
      files: [a],
      folders: 1,
    })
  })
})
