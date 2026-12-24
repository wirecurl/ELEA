import { act, createEvent, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, AssetEdit, AssetTextLine } from '@/lib/api/schema.gen'
import { type DrawnEdit, holdDrawnEdit, releaseDrawnEdits } from '@/lib/drawn-edits'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { type ApiCall, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { withWindowLayout } from '@/test/layout'
import { textLine } from '@/test/photo-text'
import { bucket, detail, entry, personal } from '@/test/timeline'

beforeEach(() => withWindowLayout())

afterEach(() => {
  getSelection()?.removeAllRanges()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  localStorage.clear()
})

const row = (top: number) => ({ left: 0, top, width: 1, height: 0.1 })
const receipt = [
  textLine('Milch', row(0.1)),
  { ...textLine('1,09', row(0.1)), goesOn: true },
  textLine('Fragen an info@example.de', row(0.5)),
]

const texts = (calls: ApiCall[]) => calls.map(({ path }) => path).filter((path) => path.includes('/text'))

/** Opens photo a, beside photo b without text, from the timeline or from a search for `find`. */
async function open(lines: AssetTextLine[], { find, asset }: { find?: string; asset?: Partial<Asset> } = {}) {
  const [photo, other] = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/places?scope=all': () => json(200, []),
    'GET /api/people?scope=all': () => json(200, { enabled: false, people: [], suggestionCount: 0 }),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 2)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [photo, other]),
    'POST /api/search': () => json(200, { assets: [photo, other], total: 2, pictures: 'searched' }),
    'GET /api/search/progress': () => json(200, {}),
    'GET /api/assets/a': () => json(200, detail(photo, asset)),
    'GET /api/assets/b': () => json(200, detail(other)),
    'GET /api/assets/a/text': () => json(200, { lines }),
    'GET /api/assets/a/preview': () => empty(),
    'GET /api/assets/a/resources/a-r/preview': () => empty(),
  })
  const { user, router } = renderApp(find === undefined ? '/photos/a' : `/search/a?q=${encodeURIComponent(find)}`)
  const viewer = await screen.findByRole('dialog')
  await within(viewer).findByRole('button', { name: m.menu_more() })
  return { calls, user, router, viewer }
}

const button = () => screen.findByRole('button', { name: m.viewer_text() })
const group = () => screen.queryByRole('group', { name: m.viewer_text() })
const marks = () => document.querySelectorAll('[data-found]')
const word = (text: string) => {
  const found = [...document.querySelectorAll('[data-word]')].find(({ textContent }) => textContent?.trim() === text)
  if (!found) throw new Error(`no word ${text}`)
  return found
}
const mouse = { pointerType: 'mouse', isPrimary: true, pointerId: 1, button: 0 }

/** Goes down with the mouse on `element` and says whether the browser goes on to select by itself. */
function press(element: Element, at: { clientX: number; clientY: number }, extra: MouseEventInit = {}) {
  fireEvent.pointerDown(element, { ...mouse, ...at })
  const down = createEvent.mouseDown(element, { ...at, detail: 1, ...extra })
  fireEvent(element, down)
  return !down.defaultPrevented
}

/** Lets the untouched photo load, 3000 by 2000 pixels. */
async function loadOriginal(viewer: HTMLElement) {
  const image = await waitFor(() => {
    const found = viewer.querySelector<HTMLImageElement>('[data-viewer-original]')
    if (!found) throw new Error('no original')
    return found
  })
  vi.spyOn(image, 'decode').mockResolvedValue()
  vi.spyOn(image, 'naturalWidth', 'get').mockReturnValue(3000)
  vi.spyOn(image, 'naturalHeight', 'get').mockReturnValue(2000)
  await act(async () => fireEvent.load(image))
}

function copied() {
  const data = new DataTransfer()
  const event = createEvent.copy(word('Milch'), { clipboardData: data })
  fireEvent(word('Milch'), event)
  return event.defaultPrevented ? data.getData('text/plain') : undefined
}

describe('text in a photo', () => {
  it('is hidden until asked for with its button or key, and stays for the next photos', async () => {
    const { user, router } = await open(receipt)
    expect((await button()).getAttribute('aria-pressed')).toBe('false')
    expect(group()).toBeNull()

    await user.click(await button())
    expect(group()?.textContent).toBe('Milch 1,09 Fragen an info@example.de ')
    await user.keyboard('w')
    expect(group()).toBeNull()
    await user.keyboard('w')
    expect(group()).toBeTruthy()

    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    await waitFor(() => expect(group()).toBeNull())
    expect(screen.queryByRole('button', { name: m.viewer_text() })).toBeNull()
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(group()).toBeTruthy())
  })

  it('has no button on a photo without text', async () => {
    const { calls } = await open([])
    await waitFor(() => expect(texts(calls)).toEqual(['/api/assets/a/text?original=false']))
    expect(screen.queryByRole('button', { name: m.viewer_text() })).toBeNull()
  })

  it('copies all of it, a line for each row', async () => {
    const { user } = await open(receipt)
    await user.click(await button())
    await user.click(screen.getByRole('button', { name: m.viewer_text_copy() }))
    expect(await screen.findByText(m.viewer_text_copied())).toBeTruthy()
    expect(await navigator.clipboard.readText()).toBe('Milch 1,09\nFragen an info@example.de')
  })

  it('selects all of it where the browser does not allow to copy', async () => {
    const { user } = await open(receipt)
    await user.click(await button())
    vi.spyOn(navigator.clipboard, 'writeText').mockRejectedValue(new DOMException('denied', 'NotAllowedError'))
    await user.click(screen.getByRole('button', { name: m.viewer_text_copy() }))
    expect(await screen.findByText(m.viewer_text_copy_failed())).toBeTruthy()
    expect(copied()).toBe('Milch 1,09\nFragen an info@example.de')
  })

  it('is selected as a whole with Ctrl+A, only while it shows', async () => {
    const { user, viewer } = await open(receipt)
    await button()
    const all = () => fireEvent.keyDown(viewer, { key: 'a', ctrlKey: true })
    expect(all()).toBe(true)
    await user.keyboard('w')
    expect(all()).toBe(false)
    expect(copied()).toBe('Milch 1,09\nFragen an info@example.de')
  })

  it('is selected with the mouse, also past the end of a word and over the photo between the lines', async () => {
    const { user, viewer } = await open([textLine('Milch', row(0.1)), textLine('Brot', row(0.5))])
    await user.click(await button())
    // The page and the photo on it are 1000 by 800 here; “Milch” is as wide as that.
    expect(press(word('Milch'), { clientX: 210, clientY: 120 })).toBe(false)
    fireEvent.pointerMove(window, { ...mouse, clientX: 600, clientY: 440 })
    expect(copied()).toBe('ilch\nBr')
    fireEvent.pointerUp(window, mouse)
    fireEvent.pointerMove(window, { ...mouse, clientX: 0, clientY: 0 })
    expect(copied()).toBe('ilch\nBr')

    // Further with Shift, a word with two clicks, and nothing after a press on the photo.
    press(word('Brot'), { clientX: 990, clientY: 440 }, { shiftKey: true })
    fireEvent.pointerUp(window, mouse)
    expect(copied()).toBe('ilch\nBrot')
    press(word('Brot'), { clientX: 500, clientY: 440 }, { detail: 2 })
    expect(copied()).toBe('Brot')
    const stage = viewer.querySelector('[data-viewer-stage]')
    if (!stage) throw new Error('no stage')
    fireEvent.pointerDown(stage, mouse)
    expect(copied()).toBeUndefined()
  })

  it('is selected by the row with three clicks', async () => {
    const { user } = await open(receipt)
    await user.click(await button())
    press(word('1,09'), { clientX: 500, clientY: 120 }, { detail: 3 })
    expect(copied()).toBe('Milch 1,09')
  })

  it('leaves a finger and the right mouse button to the browser', async () => {
    const { user } = await open(receipt)
    await user.click(await button())
    fireEvent.pointerDown(word('Milch'), { ...mouse, pointerType: 'touch' })
    const down = createEvent.mouseDown(word('Milch'))
    fireEvent(word('Milch'), down)
    expect(down.defaultPrevented).toBe(false)
    expect(press(word('Milch'), { clientX: 1, clientY: 1 }, { button: 2 })).toBe(true)
    fireEvent.contextMenu(word('Milch'))
    expect(screen.queryByRole('menu')).toBeNull()
  })

  it('opens an address outside the app, unless a selection ends on it', async () => {
    const { user } = await open(receipt)
    await user.click(await button())
    const link = screen.getByRole('link', { name: 'info@example.de' })
    expect([link.getAttribute('href'), link.getAttribute('rel')]).toEqual([
      'mailto:info@example.de',
      'noopener noreferrer',
    ])
    const click = () => {
      let prevented = false
      // Noted at the very end, where the mail program is kept from opening either way.
      const note = (event: Event) => {
        prevented = event.defaultPrevented
        event.preventDefault()
      }
      window.addEventListener('click', note, { once: true })
      fireEvent.click(link)
      return prevented
    }
    press(word('info@example.de'), { clientX: 500, clientY: 440 })
    fireEvent.pointerMove(window, { ...mouse, clientX: 900, clientY: 440 })
    fireEvent.pointerUp(window, mouse)
    expect(click()).toBe(true)
    expect(click()).toBe(false)
  })

  it('moves with the zoomed photo', async () => {
    const { user } = await open(receipt)
    await user.click(await button())
    const layer = () => document.querySelector<HTMLElement>('[data-photo-text]')?.style.transform
    // 1000 by 667 in a stage of 1000 by 800.
    expect(layer()).toMatch(/^translate\(0px, 66\.6\d*px\) scale\(0\.25\)$/)
    await user.keyboard('+')
    expect(layer()).toMatch(/^translate\(-500px, -266\.6\d*px\) scale\(0\.5\)$/)
  })

  it('is asked for anew for the untouched photo while that shows', async () => {
    const rendering = { id: 'r', geometryId: 'g', width: 3000, height: 2000, size: 1 }
    const edit: AssetEdit = { settings: { ...UNEDITED, mirrored: true }, state: 'ready', rendering }
    const { calls, user, viewer } = await open(receipt, { asset: { edit } })
    await user.click(await button())
    await loadOriginal(viewer)
    await user.keyboard('o')
    await waitFor(() =>
      expect(texts(calls)).toEqual(['/api/assets/a/text?original=false', '/api/assets/a/text?original=true']),
    )
    await waitFor(() => expect(group()).toBeTruthy())
  })

  it('is gone while the untouched photo of an edit from a phone shows, another file than was read', async () => {
    const [taken] = detail(entry('a', '2024-06', 20)).resources
    if (!taken) throw new Error('no file')
    const resources: Asset['resources'] = [taken, { ...taken, id: 'a-s', role: 'fullSizePhoto' }]
    const { calls, user, viewer } = await open(receipt, { asset: { resources, primaryResourceId: 'a-s' } })
    await user.click(await button())
    await loadOriginal(viewer)
    await user.keyboard('o')
    expect(group()).toBeNull()
    expect(screen.queryByRole('button', { name: m.viewer_text_copy() })).toBeNull()
    await user.keyboard('o')
    expect(group()).toBeTruthy()
    expect(texts(calls)).toEqual(['/api/assets/a/text?original=false'])
  })

  it('is gone while the photo shows an edit the server has not drawn yet, in which it is elsewhere', async () => {
    const { user } = await open(receipt)
    await user.click(await button())
    const drawn: DrawnEdit = {
      edit: { ...UNEDITED, quarterTurns: 1 },
      url: 'blob:drawn',
      image: new Image(),
      aspect: 2 / 3,
    }
    act(() => holdDrawnEdit('a', drawn))
    expect(group()).toBeNull()
    act(() => releaseDrawnEdits([['a', drawn]]))
    expect(group()).toBeTruthy()
  })

  it('is listed with its key among the shortcuts and in the menu', async () => {
    const { user } = await open(receipt)
    await button()
    await user.keyboard('?')
    const help = await screen.findByRole('dialog', { name: m.shortcuts_title() })
    expect(within(help).getByText(m.viewer_text())).toBeTruthy()
    await user.keyboard('{Escape}')
    await user.click(await screen.findByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_view() }))
    fireEvent.click(await screen.findByRole('menuitem', { name: m.viewer_text_show() }))
    expect(group()).toBeTruthy()
  })
})

describe('text a photo was found by', () => {
  const found = [textLine('Milch', row(0.1), ['Milch']), textLine('Brot', row(0.5))]

  it('is marked at once, stays marked in the text, and goes once that is put away', async () => {
    const { calls, user } = await open(found, { find: 'milch' })
    await waitFor(() => expect(marks()).toHaveLength(1))
    expect(texts(calls)).toEqual(['/api/assets/a/text?find=milch&original=false'])
    expect(group()).toBeNull()
    expect((await button()).getAttribute('aria-pressed')).toBe('false')

    await user.keyboard('w')
    expect(group()).toBeTruthy()
    expect(marks()).toHaveLength(1)
    await user.keyboard('w')
    expect(marks()).toHaveLength(0)
  })

  it('marks nothing on a photo that was found by what it shows', async () => {
    await open(receipt, { find: 'einkauf' })
    await button()
    expect(document.querySelector('[data-photo-text]')).toBeNull()
  })
})
