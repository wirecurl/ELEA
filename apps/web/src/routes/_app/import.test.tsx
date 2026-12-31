import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { POLL_MS } from '@/components/import/import-page'
import type { Import, ImportPreview, ImportProgress, ImportRemark } from '@/lib/api/schema.gen'
import { formatBytes, formatDate, formatDateTime } from '@/lib/format'
import { importUploads } from '@/lib/import'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal, shared } from '@/test/timeline'

afterEach(() => {
  importUploads.stop()
  vi.unstubAllGlobals()
})

const ID = '01890a5d-ac96-774b-bcce-b302099a9001'
const nothing: ImportProgress = {
  total: 0,
  created: 0,
  extended: 0,
  present: 0,
  updated: 0,
  repeated: 0,
  skipped: 0,
  failed: 0,
  undone: 0,
}
const preview: ImportPreview = {
  takeout: true,
  photos: 1200,
  videos: 34,
  sidecars: 0,
  albums: 5,
  newBytes: 5_000_000_000,
  alreadyThere: 0,
  withoutDate: 0,
  withoutData: 0,
  withoutFile: 0,
  describedBefore: 0,
  fromOthers: 0,
  archived: 0,
  trashed: 0,
  locked: 0,
  deletedBefore: 0,
  unreadable: 0,
  otherFiles: 0,
  missingParts: [],
  brokenArchives: [],
}

const one = (change: Partial<Import> = {}): Import => ({
  id: ID,
  state: 'collecting',
  createdAt: '2026-12-20T10:00:00Z',
  startedAt: null,
  finishedAt: null,
  expiresAt: null,
  folder: null,
  waiting: false,
  problem: null,
  undoable: false,
  automatic: false,
  freedBytes: 0,
  files: { count: 0, complete: 0, bytes: 0, receivedBytes: 0, scanned: 0 },
  options: { albums: true, archived: true, others: true, library: null },
  preview: null,
  sharedAlbums: [],
  progress: nothing,
  ...change,
})
const ready = (change: Partial<ImportPreview> = {}, more: Partial<Import> = {}) =>
  one({ state: 'ready', preview: { ...preview, ...change }, ...more })
const running = (progress: Partial<ImportProgress> = {}, change: Partial<Import> = {}) =>
  one({
    state: 'running',
    startedAt: '2026-12-20T11:00:00Z',
    preview,
    progress: { ...nothing, ...progress },
    ...change,
  })
const done = (progress: Partial<ImportProgress> = {}, change: Partial<Import> = {}) =>
  running(progress, { state: 'done', finishedAt: '2026-12-20T12:00:00Z', ...change })

type Handlers = Parameters<typeof mockApi>[0]

/** Opens the page with `imports`, which a test may change, as the server's. */
async function openImports(imports: Import[] = [], handlers: Handlers = {}, folderAvailable = false) {
  const calls = mockApi({
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    ...shellApi(),
    'GET /api/imports': () => json(200, { imports, folderAvailable }),
    ...handlers,
  })
  const rendered = renderApp('/import')
  await screen.findByRole('heading', { level: 1, name: m.nav_import() })
  return { calls, ...rendered }
}

/** Uploads answer as stored, except for the names in `refused`; with `hang` they never answer. */
function stubUploads({ hang = false, refused = [] }: { hang?: boolean; refused?: string[] } = {}) {
  const sent: string[] = []
  class FakeXhr extends EventTarget {
    readonly upload = new EventTarget()
    status = 0
    responseText = ''
    #name = ''
    open() {}
    setRequestHeader(name: string, value: string) {
      if (name === 'Elea-Filename') this.#name = decodeURIComponent(value)
    }
    getResponseHeader() {
      return null
    }
    send(body: File) {
      sent.push(this.#name)
      if (hang) return
      setTimeout(() => {
        const bad = refused.includes(this.#name)
        this.status = bad ? 413 : 201
        this.responseText = JSON.stringify(
          bad
            ? { error: 'payload_too_large', message: 'test' }
            : { id: 'f', name: this.#name, bytes: body.size, receivedBytes: body.size },
        )
        this.dispatchEvent(new Event('load'))
      }, 0)
    }
    abort() {
      this.dispatchEvent(new Event('abort'))
    }
  }
  vi.stubGlobal('XMLHttpRequest', FakeXhr)
  return sent
}

function inputs() {
  const [archives, folder] = document.querySelectorAll('main input[type="file"]')
  if (!(archives instanceof HTMLInputElement && folder instanceof HTMLInputElement)) throw new Error('no file inputs')
  return { archives, folder }
}

const inFolder = (path: string, type = '') =>
  Object.defineProperty(new File(['x'], path.slice(path.lastIndexOf('/') + 1), { type }), 'webkitRelativePath', {
    value: path,
  })
const button = (name: string) => screen.findByRole('button', { name })

describe('a new import', () => {
  it('is reached from the menu of the user and explains how to get the photos from Google', async () => {
    mockApi({
      'GET /api/me': () => json(200, me),
      'GET /api/libraries': () => json(200, [personal]),
      ...shellApi(),
      'GET /api/imports': () => json(200, { imports: [], folderAvailable: false }),
      'GET /api/timeline/buckets': () => json(200, []),
    })
    const { user } = renderApp('/')
    await user.click(await button(m.user_menu_label()))
    await user.click(await screen.findByRole('menuitem', { name: m.nav_import() }))

    expect(await screen.findByText(m.import_guide_select())).toBeTruthy()
    expect(screen.getByRole('link', { name: 'takeout.google.com' }).getAttribute('href')).toBe(
      'https://takeout.google.com',
    )
    expect(screen.queryByRole('button', { name: m.import_choose_server_folder() })).toBeNull()

    await user.click(await button(m.import_guide_others()))
    expect(await screen.findByText(m.import_guide_others_text())).toBeTruthy()
  })

  it('uploads the picked archives and has the server look through them', async () => {
    const imports: Import[] = []
    const sent = stubUploads()
    const { calls, user } = await openImports(imports, {
      'POST /api/imports': () => {
        imports.push(one())
        return json(201, one())
      },
      [`GET /api/imports/${ID}/files`]: () => json(200, { files: [], hasMore: false }),
      [`POST /api/imports/${ID}/scan`]: () => {
        imports[0] = one({ state: 'scanning', files: { ...one().files, count: 2, complete: 2, scanned: 1 } })
        return json(200, imports[0])
      },
    })
    await button(m.import_choose_archives())
    await user.upload(inputs().archives, [new File(['x'], 'takeout-001.zip'), new File(['x'], 'takeout-002.zip')])

    expect(await screen.findByText(m.import_scanning_files({ done: '1', total: '2' }))).toBeTruthy()
    expect(screen.getByRole('progressbar', { name: m.import_scanning_title() }).getAttribute('aria-valuenow')).toBe(
      '50',
    )
    expect(sent.toSorted()).toEqual(['takeout-001.zip', 'takeout-002.zip'])
    expect(calls.find(({ method }) => method === 'POST')?.body).toEqual({})
  })

  it('says what of a folder it leaves behind, and opens no import for nothing', async () => {
    stubUploads({ hang: true })
    const { calls, user } = await openImports([], {
      'POST /api/imports': () => json(201, one()),
      [`GET /api/imports/${ID}/files`]: () => json(200, { files: [], hasMore: false }),
    })
    await button(m.import_choose_folder())
    expect(inputs().folder.webkitdirectory).toBe(true)
    await user.upload(inputs().folder, [inFolder('docs/letter.pdf')])
    expect(await screen.findByText(m.import_nothing_picked())).toBeTruthy()
    expect(calls.some(({ method }) => method === 'POST')).toBe(false)

    await user.upload(inputs().folder, [inFolder('trip/a.jpg', 'image/jpeg'), inFolder('trip/notes.txt')])
    expect(await screen.findByText(m.import_left_behind({ count: 1, shown: '1' }))).toBeTruthy()
    expect(await screen.findByText('trip/a.jpg')).toBeTruthy()
  })

  it('takes dropped files', async () => {
    const sent = stubUploads({ hang: true })
    await openImports([], {
      'POST /api/imports': () => json(201, one()),
      [`GET /api/imports/${ID}/files`]: () => json(200, { files: [], hasMore: false }),
    })
    const file = new File(['x'], 'takeout-001.zip')
    const dataTransfer = {
      types: ['Files'],
      items: [{ kind: 'file', getAsFile: () => file, webkitGetAsEntry: () => null }],
    }
    fireEvent.drop(await screen.findByText(m.import_pick_description()), { dataTransfer })
    await waitFor(() => expect(sent).toEqual(['takeout-001.zip']))
  })

  it('reads a folder on the server', async () => {
    const imports: Import[] = []
    const { calls, user } = await openImports(
      imports,
      {
        'GET /api/imports/folders?path=': () => json(200, { folders: ['disk'], files: 0 }),
        'GET /api/imports/folders?path=disk': () => json(200, { folders: ['2004 & 2005'], files: 3 }),
        'GET /api/imports/folders?path=disk%2F2004+%26+2005': () => json(200, { folders: [], files: 1 }),
        'POST /api/imports': () => {
          imports.push(one({ state: 'scanning', folder: 'disk', progress: { ...nothing, total: 7 } }))
          return json(201, imports[0])
        },
      },
      true,
    )
    await user.click(await button(m.import_choose_server_folder()))
    const dialog = within(await screen.findByRole('dialog'))
    expect(dialog.getByText(m.import_server_root())).toBeTruthy()
    await user.click(await dialog.findByRole('button', { name: 'disk' }))
    expect(await dialog.findByText(m.import_server_files({ count: 3, shown: '3' }))).toBeTruthy()
    await user.click(dialog.getByRole('button', { name: '2004 & 2005' }))
    expect(await dialog.findByText('disk / 2004 & 2005')).toBeTruthy()
    await user.click(dialog.getByRole('button', { name: m.import_server_up() }))
    await dialog.findByText(m.import_server_files({ count: 3, shown: '3' }))
    await user.click(dialog.getByRole('button', { name: m.import_server_choose() }))

    expect(await screen.findByText(m.import_scanning_found({ count: 7, shown: '7' }))).toBeTruthy()
    expect(calls.find(({ method }) => method === 'POST')?.body).toEqual({ folder: 'disk' })
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
  })

  it('says when the folder on the server cannot be read', async () => {
    const { user } = await openImports(
      [],
      { 'GET /api/imports/folders': () => apiError(404, 'import_folder_not_found') },
      true,
    )
    await user.click(await button(m.import_choose_server_folder()))
    const dialog = within(await screen.findByRole('dialog'))
    expect(await dialog.findByText(m.error_import_folder_not_found())).toBeTruthy()
    expect(dialog.getByRole('button', { name: m.import_server_choose() }).hasAttribute('disabled')).toBe(true)
  })
})

describe('files that are not all there', () => {
  const interrupted = one({
    files: { count: 3, complete: 2, bytes: 30, receivedBytes: 24, scanned: 0 },
    expiresAt: '2027-01-03T10:00:00Z',
  })

  it('shows after a reload what arrived and until when it is kept', async () => {
    await openImports([interrupted])
    expect(await screen.findByText(m.import_arrived({ done: '2', total: '3', size: formatBytes(24) }))).toBeTruthy()
    expect(screen.getByText(m.import_expires({ date: formatDate('2027-01-03T10:00:00Z') }))).toBeTruthy()
    expect(screen.getByText(m.import_pick_again())).toBeTruthy()
  })

  it('goes on without what did not arrive', async () => {
    const imports = [interrupted]
    const { calls, user } = await openImports(imports, {
      [`GET /api/imports/${ID}/files`]: () =>
        json(200, {
          files: [
            { id: 'f1', name: 'a.zip', bytes: 10, receivedBytes: 10 },
            { id: 'f2', name: 'b.zip', bytes: 10, receivedBytes: 4 },
          ],
          hasMore: false,
        }),
      [`DELETE /api/imports/${ID}/files/f2`]: () => empty(),
      [`POST /api/imports/${ID}/scan`]: () => {
        imports[0] = one({ state: 'scanning' })
        return json(200, imports[0])
      },
    })
    await user.click(await button(m.import_go_on_without()))
    expect(await screen.findByRole('heading', { name: m.import_scanning_title() })).toBeTruthy()
    expect(calls.filter(({ method }) => method === 'DELETE').map(({ path }) => path)).toEqual([
      `/api/imports/${ID}/files/f2`,
    ])
  })

  it('names the files that failed and tries them again', async () => {
    const sent = stubUploads({ refused: ['large.zip'] })
    const { user } = await openImports([one()], {
      [`GET /api/imports/${ID}/files`]: () => json(200, { files: [], hasMore: false }),
    })
    await button(m.import_choose_archives())
    await user.upload(inputs().archives, [new File(['x'], 'large.zip'), new File(['x'], 'b.zip')])

    expect(await screen.findByText(`large.zip: ${m.error_payload_too_large()}`)).toBeTruthy()
    await user.click(screen.getByRole('button', { name: m.error_retry() }))
    await waitFor(() => expect(sent.filter((name) => name === 'large.zip')).toHaveLength(2))
    expect(sent.filter((name) => name === 'b.zip')).toHaveLength(1)
  })

  it('stops uploading and discards the import only after a question', async () => {
    const imports = [one()]
    stubUploads({ hang: true })
    const { calls, user } = await openImports(imports, {
      [`GET /api/imports/${ID}/files`]: () => json(200, { files: [], hasMore: false }),
      [`DELETE /api/imports/${ID}`]: () => {
        imports.pop()
        return empty()
      },
    })
    await button(m.import_choose_archives())
    await user.upload(inputs().archives, [new File(['x'], 'a.zip')])
    const leaving = new Event('beforeunload', { cancelable: true })
    await button(m.import_upload_stop())
    window.dispatchEvent(leaving)
    expect(leaving.defaultPrevented).toBe(true)
    await user.click(await button(m.import_upload_stop()))
    expect(await screen.findByRole('heading', { name: m.import_collecting_title() })).toBeTruthy()

    await user.click(await button(m.import_discard()))
    const question = within(await screen.findByRole('alertdialog'))
    expect(question.getByText(m.import_discard_description())).toBeTruthy()
    expect(calls.some(({ method }) => method === 'DELETE')).toBe(false)
    await user.click(question.getByRole('button', { name: m.import_discard() }))
    expect(await screen.findByRole('heading', { name: m.import_title() })).toBeTruthy()
  })
})

describe('the preview', () => {
  it('shows what the files hold and starts nothing by itself', async () => {
    const { calls } = await openImports([
      ready({ alreadyThere: 1, sidecars: 7, withoutDate: 2, trashed: 3, locked: 4, unreadable: 5, otherFiles: 6 }),
    ])
    expect(await screen.findByText(m.import_preview_description())).toBeTruthy()
    const figure = (label: string) =>
      screen.getByText(label, { selector: 'dt' }).parentElement?.querySelector('dd')?.textContent
    expect(figure(m.import_photos())).toBe('1,200')
    expect(figure(m.import_videos())).toBe('34')
    expect(figure(m.import_albums())).toBe('5')
    expect(figure(m.import_new_bytes())).toBe(formatBytes(preview.newBytes))
    for (const line of [
      m.import_detail_already_there({ count: 1, shown: '1' }),
      m.import_detail_sidecars({ count: 7, shown: '7' }),
      m.import_detail_without_date_google({ count: 2, shown: '2' }),
      m.import_detail_trashed({ count: 3, shown: '3' }),
      m.import_detail_locked({ count: 4, shown: '4' }),
      m.import_detail_unreadable({ count: 5, shown: '5' }),
      m.import_detail_other_files({ count: 6, shown: '6' }),
    ]) {
      expect(screen.getByText(line)).toBeTruthy()
    }
    expect(screen.queryByText(m.import_incomplete_title())).toBeNull()
    expect(calls.some(({ method }) => method === 'POST')).toBe(false)
  })

  it('offers only choices that matter, and sends them', async () => {
    const imports = [ready({ archived: 7, fromOthers: 8 })]
    const { calls, user } = await openImports(imports, {
      'GET /api/libraries': () => json(200, [personal, shared]),
      [`POST /api/imports/${ID}/start`]: () => {
        imports[0] = running({ total: 1234, created: 10 })
        return json(200, imports[0])
      },
    })
    const albums = await screen.findByRole('switch', { name: m.import_option_albums() })
    expect(albums.getAttribute('aria-checked')).toBe('true')
    await user.click(screen.getByRole('switch', { name: m.import_option_archived({ count: 7, shown: '7' }) }))
    await user.click(screen.getByRole('switch', { name: m.import_option_others({ count: 8, shown: '8' }) }))
    const library = await screen.findByRole('combobox', { name: m.import_library() })
    expect(library.textContent).toContain(m.import_library_rules())
    await user.click(library)
    await user.click(await screen.findByRole('option', { name: m.import_library_shared() }))
    await user.click(await button(m.import_start()))

    expect(await screen.findByText(m.import_progress({ done: '10', total: '1,234' }))).toBeTruthy()
    expect(calls.find(({ path }) => path.endsWith('/start'))?.body).toEqual({
      albums: true,
      archived: false,
      others: false,
      library: 'shared',
    })
  })

  it('says which albums others see before it adds to them', async () => {
    const sharedAlbums = [
      { id: 'a', name: 'Beach', memberCount: 1, linkCount: 0 },
      { id: 'b', name: 'Lake', memberCount: 0, linkCount: 2 },
    ]
    const { user } = await openImports([ready({ takeout: false }, { sharedAlbums })])
    const folders = await screen.findByRole('switch', { name: m.import_option_folders() })
    expect(screen.queryByText(m.import_shared_albums_title())).toBeNull()

    await user.click(folders)

    expect(await screen.findByText(m.import_shared_albums_title())).toBeTruthy()
    expect(screen.getByText(m.import_shared_albums({ names: 'Beach and Lake' }))).toBeTruthy()
  })

  it('leaves albums of plain folders and the library to who asks for them', async () => {
    const imports = [ready({ takeout: false, withoutDate: 2 })]
    const { calls, user } = await openImports(imports, {
      [`POST /api/imports/${ID}/start`]: () => {
        imports[0] = running()
        return json(200, imports[0])
      },
    })
    const folders = await screen.findByRole('switch', { name: m.import_option_folders() })
    expect(folders.getAttribute('aria-checked')).toBe('false')
    expect(screen.getByText(m.import_folders())).toBeTruthy()
    expect(screen.getByText(m.import_detail_without_date({ count: 2, shown: '2' }))).toBeTruthy()
    expect(screen.queryByRole('combobox')).toBeNull()
    await user.click(await button(m.import_start()))
    await screen.findByRole('heading', { name: m.import_running_title() })
    expect(calls.find(({ path }) => path.endsWith('/start'))?.body).toEqual({
      albums: false,
      archived: true,
      others: true,
      library: null,
    })
  })

  it('warns of missing parts and takes them afterwards', async () => {
    const sent = stubUploads({ hang: true })
    const { user } = await openImports(
      [ready({ missingParts: ['takeout-002.zip'], brokenArchives: ['takeout-003.zip'], withoutFile: 9 })],
      { [`GET /api/imports/${ID}/files`]: () => json(200, { files: [], hasMore: false }) },
    )
    expect(await screen.findByText(m.import_missing_parts({ names: 'takeout-002.zip' }))).toBeTruthy()
    expect(screen.getByText(m.import_broken_archives({ names: 'takeout-003.zip' }))).toBeTruthy()
    expect(screen.getByText(m.import_without_file({ count: 9, shown: '9' }))).toBeTruthy()
    await user.upload(inputs().archives, [new File(['x'], 'takeout-002.zip')])
    expect(await screen.findByRole('heading', { name: m.import_uploading_title() })).toBeTruthy()
    await waitFor(() => expect(sent).toEqual(['takeout-002.zip']))
  })

  it('has nothing to start when the files bring nothing', async () => {
    await openImports([ready({ photos: 0, videos: 0, albums: 0, newBytes: 0, sidecars: 3 })])
    expect((await button(m.import_start())).hasAttribute('disabled')).toBe(true)
  })

  it.each([
    ['descriptions', { describedBefore: 2 }],
    ['the title of an album', { albums: 1 }],
    ['an edited version', { newBytes: 10 }],
  ])('starts with only %s of photos from an earlier part', async (_, found) => {
    await openImports([ready({ photos: 0, videos: 0, albums: 0, newBytes: 0, ...found })])
    expect((await button(m.import_start())).hasAttribute('disabled')).toBe(false)
  })

  it('says how many photos from an earlier part gain something', async () => {
    await openImports([ready({ describedBefore: 2 })])
    expect(await screen.findByText(m.import_detail_described_before({ count: 2, shown: '2' }))).toBeTruthy()
  })

  it('keeps the choices when the start is refused', async () => {
    const { user } = await openImports([ready()], {
      [`POST /api/imports/${ID}/start`]: () => apiError(409, 'import_busy'),
    })
    const albums = await screen.findByRole('switch', { name: m.import_option_albums() })
    await user.click(albums)
    await user.click(await button(m.import_start()))
    expect(await screen.findByText(m.error_import_busy())).toBeTruthy()
    expect(screen.getByRole('switch', { name: m.import_option_albums() }).getAttribute('aria-checked')).toBe('false')
  })
})

describe('an import under way', () => {
  it('follows the server until it is done and says what was freed', async () => {
    const imports = [running({ total: 4, created: 1 })]
    await openImports(imports)
    expect(await screen.findByText(m.import_progress({ done: '1', total: '4' }))).toBeTruthy()
    imports[0] = done({ total: 4, created: 2, present: 1, skipped: 1 }, { freedBytes: 5_000_000 })
    expect(
      await screen.findByText(new RegExp(m.import_past_freed({ size: formatBytes(5_000_000) })), undefined, {
        timeout: POLL_MS * 4,
      }),
    ).toBeTruthy()
    expect(screen.getByRole('heading', { name: m.import_title() })).toBeTruthy()
  })

  it('pauses and goes on', async () => {
    const imports = [running({ total: 4 })]
    const answer = (state: Import['state']) => () => {
      imports[0] = running({ total: 4 }, { state })
      return json(200, imports[0])
    }
    const { user } = await openImports(imports, {
      [`POST /api/imports/${ID}/pause`]: answer('paused'),
      [`POST /api/imports/${ID}/resume`]: answer('running'),
    })
    await user.click(await button(m.import_pause()))
    expect(await screen.findByRole('heading', { name: m.import_paused_title() })).toBeTruthy()
    await user.click(await button(m.import_resume()))
    expect(await screen.findByRole('heading', { name: m.import_running_title() })).toBeTruthy()
  })

  it('says why it stopped and ends it only after a question', async () => {
    const stopped = { problem: 'insufficient_storage', expiresAt: '2027-01-03T10:00:00Z' }
    const imports = [running({ total: 4, created: 1 }, { state: 'paused', ...stopped })]
    const { calls, user } = await openImports(imports, {
      [`POST /api/imports/${ID}/cancel`]: () => {
        imports[0] = done({ total: 4, created: 1 }, { state: 'cancelled', undoable: true })
        return json(200, imports[0])
      },
    })
    expect(await screen.findByText(m.error_insufficient_storage())).toBeTruthy()
    await user.click(await button(m.import_cancel()))
    const question = within(await screen.findByRole('alertdialog'))
    expect(calls.some(({ method }) => method === 'POST')).toBe(false)
    await user.click(question.getByRole('button', { name: m.import_cancel() }))
    expect(await screen.findByText(m.import_cancelled())).toBeTruthy()
    expect(await screen.findByText(m.import_state_cancelled())).toBeTruthy()
  })

  it('has files that could not be read looked through again', async () => {
    const imports = [one({ state: 'failed', problem: 'import_folder_not_found', folder: 'disk' })]
    const { user } = await openImports(imports, {
      [`POST /api/imports/${ID}/scan`]: () => {
        imports[0] = one({ state: 'scanning', folder: 'disk', waiting: true })
        return json(200, imports[0])
      },
    })
    expect(await screen.findByText(m.error_import_folder_not_found())).toBeTruthy()
    await user.click(await button(m.error_retry()))
    expect(await screen.findByText(m.import_waiting())).toBeTruthy()
  })
})

describe('earlier imports', () => {
  const past = done({ total: 5, created: 3, extended: 0, present: 0, skipped: 2 }, { undoable: true })
  const date = formatDateTime('2026-12-20T11:00:00Z')
  const remark = (path: string, reason: ImportRemark['reason']): ImportRemark => ({
    path,
    file: 'takeout-001.zip',
    outcome: 'skipped',
    reason,
  })

  it('tells the imports the server started from those somebody did', async () => {
    await openImports([
      done({ total: 1, created: 1 }, { automatic: true }),
      done({ total: 1, created: 1 }, { id: 'own' }),
    ])
    const [automatic, own] = await screen.findAllByRole('listitem', { name: m.import_past_of({ date }) })
    if (!automatic || !own) throw new Error('two imports are listed')

    expect(within(automatic).getByText(m.import_automatic())).toBeTruthy()
    expect(within(own).queryByText(m.import_automatic())).toBeNull()
  })

  it('says what came in and leaves out what does not apply', async () => {
    await openImports([
      done({ total: 13, created: 1, extended: 2, present: 1, updated: 1, repeated: 9 }),
      done({ total: 4, created: 1, undone: 3 }, { id: 'undone', state: 'undone' }),
    ])
    const [first, second] = await screen.findAllByRole('listitem', { name: m.import_past_of({ date }) })
    const lines = (item: HTMLElement | undefined) =>
      Array.from(item?.querySelectorAll('p > span') ?? [], (line) => line.textContent)
    expect(lines(first)).toEqual([
      m.import_past_created({ count: 1, shown: '1' }),
      m.import_past_extended({ count: 2, shown: '2' }),
      m.import_past_present({ count: 1, shown: '1' }),
      m.import_past_updated({ count: 1, shown: '1' }),
      m.import_past_repeated({ count: 9, shown: '9' }),
    ])
    expect(lines(second)).toEqual([
      m.import_past_undone({ count: 3, shown: '3' }),
      m.import_past_kept({ count: 1, shown: '1' }),
    ])
    expect(within(second ?? document.body).getByText(m.import_state_undone())).toBeTruthy()
  })

  it('takes an import back after saying what that means', async () => {
    const imports = [past]
    const { user } = await openImports(imports, {
      [`POST /api/imports/${ID}/undo`]: () => {
        imports[0] = running({ total: 5, created: 1, undone: 1, skipped: 2 }, { state: 'undoing' })
        return json(200, imports[0])
      },
    })
    await user.click(await button(m.import_undo_of({ date })))
    const question = within(await screen.findByRole('alertdialog'))
    expect(question.getByText(m.import_undo_description({ shown: '3' }))).toBeTruthy()
    await user.click(question.getByRole('button', { name: m.import_undo() }))
    const bar = await screen.findByRole('progressbar', { name: m.import_undoing_title() })
    expect(bar.getAttribute('aria-valuenow')).toBe('50')
  })

  it('cannot take one back while another is open or when nothing is left to take back', async () => {
    const other = '01890a5d-ac96-774b-bcce-b302099a9002'
    await openImports([one(), { ...past, id: other }, { ...past, id: 'none', startedAt: null, undoable: false }])
    expect((await button(m.import_undo_of({ date }))).hasAttribute('disabled')).toBe(true)
    expect(screen.getAllByRole('button', { name: /^Take back/ })).toHaveLength(1)
  })

  it('lists what was left out page by page and saves all of it', async () => {
    const { user } = await openImports([past], {
      [`GET /api/imports/${ID}/report?after=0`]: () => json(200, { remarks: [remark('a.txt', 'notMedia')], next: 7 }),
      [`GET /api/imports/${ID}/report?after=7`]: () => json(200, { remarks: [remark('b.jpg', 'empty')], next: null }),
    })
    const saved: Blob[] = []
    vi.stubGlobal('URL', Object.assign(URL, { createObjectURL: (blob: Blob) => (saved.push(blob), 'blob:report') }))
    await user.click(await button(m.import_report_of({ date })))
    const dialog = within(await screen.findByRole('dialog'))
    expect(await dialog.findByText('a.txt')).toBeTruthy()
    expect(dialog.queryByText('b.jpg')).toBeNull()
    await user.click(dialog.getByRole('button', { name: m.import_report_more() }))
    expect(await dialog.findByText('b.jpg')).toBeTruthy()
    expect(dialog.getByText(`${m.import_outcome_skipped()}: ${m.import_reason_empty()}`)).toBeTruthy()

    await user.click(dialog.getByRole('button', { name: m.import_report_download() }))
    await waitFor(() => expect(saved).toHaveLength(1))
    const text = await saved[0]?.text()
    expect(text).toContain('a.txt')
    expect(text).toContain('b.jpg')
  })

  it('says when everything came in', async () => {
    const { user } = await openImports([past], {
      [`GET /api/imports/${ID}/report`]: () => json(200, { remarks: [], next: null }),
    })
    await user.click(await button(m.import_report_of({ date })))
    expect(await screen.findByText(m.import_report_empty())).toBeTruthy()
  })
})
