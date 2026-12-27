import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { EditHistoryEntry } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { apiError, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import {
  api,
  edited,
  editorEnvironment,
  findEditor,
  openEditor,
  pixels,
  save,
  type User,
  viewer,
} from '@/test/photo-editor'

editorEnvironment()

const contrast = (value: number) => ({ ...UNEDITED, adjustments: { contrast: value } })
const entries: EditHistoryEntry[] = [
  {
    id: 1,
    action: 'edited',
    author: { id: 'u', name: 'Anna' },
    createdAt: '2026-12-01T10:00:00Z',
    edit: contrast(20),
    steps: [{ edit: { ...UNEDITED, quarterTurns: 1 } }, { edit: contrast(20) }],
    undone: true,
  },
  {
    id: 2,
    action: 'edited',
    author: null,
    createdAt: '2026-12-02T10:00:00Z',
    edit: contrast(40),
    steps: [],
    undone: false,
  },
]
const withHistory = () =>
  api(edited({ settings: contrast(40) }), { 'GET /api/assets/a/edits': () => json(200, { entries }) })

const wideWindow = (wide: boolean) =>
  vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({
    matches: wide && query === '(min-width: 1280px)',
    media: query,
    onchange: null,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
    addListener: () => undefined,
    removeListener: () => undefined,
    dispatchEvent: () => false,
  }))

const states = (part: HTMLElement) =>
  within(part)
    .getAllByRole('listitem')
    .map((item) => within(item).getAllByRole('button')[0])
const current = () => document.querySelector('[aria-current]')?.textContent

async function showHistory(user: User) {
  await user.keyboard('h')
  return screen.findByRole('region', { name: m.history_saved() })
}

describe('the history of a photo', () => {
  it('lists the newest first, with who changed what, and the steps in between', async () => {
    wideWindow(true)
    withHistory()
    const { user } = renderApp('/photos/a')
    await openEditor(user)
    const list = await showHistory(user)

    const texts = states(list).map((state) => state.textContent)
    expect(texts[0]).toContain(`Contrast +40${m.history_author_gone()}`)
    expect(texts[1]).toContain('Contrast +20Anna')
    expect(texts[1]).toContain(m.history_undone_since())
    expect(texts[2]).toBe(m.history_original())
    expect(screen.queryByRole('region', { name: m.history_now() })).toBeNull()
    expect(current()).toBe(texts[0])

    await user.click(within(list).getByRole('button', { name: m.history_steps({ count: 2, shown: '2' }) }))
    await user.click(await within(list).findByRole('button', { name: m.history_turned() }))
    const now = screen.getByRole('region', { name: m.history_now() })
    expect(states(now)).toHaveLength(1)
    expect(current()).toBe(states(now)[0].textContent)
  })

  it('goes back to an earlier version and saves that as a new one', async () => {
    wideWindow(true)
    const calls = withHistory()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const list = await showHistory(user)

    await user.click(states(list)[1])
    await user.keyboard('r')
    expect(pixels(editor)).toBe(m.info_pixels({ width: 2000, height: 3000 }))
    const now = screen.getByRole('region', { name: m.history_now() })
    expect(states(now).map((state) => state.textContent)).toEqual([m.history_turned(), 'Contrast +20'])
    // Back to what it was opened with, which is no new step.
    await user.click(states(list)[0])
    expect(states(now)).toHaveLength(2)
    expect(current()).toContain('Contrast +40')
    await user.click(states(now)[1])
    await save(user, editor)

    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    const [command] = commandsIn(calls)
    if (command?.type !== 'setPhotoEdit') throw new Error('not an edit')
    expect(command.edit).toEqual({ ...contrast(20), perspective: {}, masks: [], retouch: [] })
    expect(command.steps?.map(({ edit }) => edit)).toEqual([
      contrast(20),
      { ...contrast(20), quarterTurns: 1 },
      contrast(20),
    ])
  })

  it('opens from the details of the photo, on a small screen as a sheet that closes on a choice', async () => {
    wideWindow(false)
    withHistory()
    const { user } = renderApp('/photos/a')
    await viewer()
    await user.keyboard('i')
    await user.click(await screen.findByRole('button', { name: m.history_title() }))
    const sheet = await screen.findByRole('dialog', { name: m.history_title() })
    fireEvent.load(document.querySelector('img[src="/api/assets/a/preview?unedited=true"]') ?? sheet)
    const list = await within(sheet).findByRole('region', { name: m.history_saved() })

    // The keys of the editor are not meant here.
    await user.keyboard('r')
    await user.click(states(list)[2])

    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.history_title() })).toBeNull())
    const editor = await findEditor()
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
    expect(within(editor).getByRole('button', { name: m.edit_undo() }).getAttribute('aria-disabled')).not.toBe('true')
  })

  it('opens and closes from the menu', async () => {
    wideWindow(true)
    withHistory()
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    const choose = async (name: string) => {
      await user.click(within(editor).getByRole('button', { name: m.menu_more() }))
      await user.click(await screen.findByRole('menuitem', { name }))
    }
    await choose(m.edit_history_show())
    expect(await within(editor).findByRole('region', { name: m.history_saved() })).toBeTruthy()
    await choose(m.edit_history_hide())
    await waitFor(() => expect(within(editor).queryByRole('region', { name: m.history_saved() })).toBeNull())
  })

  it('says when it cannot be loaded, and still shows the steps', async () => {
    wideWindow(true)
    api(null, { 'GET /api/assets/a/edits': () => apiError(500, 'internal') })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.keyboard('hr')

    expect(await within(editor).findByRole('button', { name: m.error_retry() })).toBeTruthy()
    const now = screen.getByRole('region', { name: m.history_now() })
    expect(states(now).map((state) => state.textContent)).toEqual([m.history_turned(), m.history_opened()])
  })

  it('goes back to how the photo was opened, which is not among what was saved', async () => {
    wideWindow(true)
    api(edited({ settings: contrast(30) }), { 'GET /api/assets/a/edits': () => json(200, { entries }) })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await showHistory(user)
    const now = screen.getByRole('region', { name: m.history_now() })
    expect(states(now).map((state) => state.textContent)).toEqual([m.history_opened()])
    expect(current()).toBe(m.history_opened())

    await user.keyboard('r')
    expect(current()).toBe(m.history_turned())
    await user.click(within(now).getByRole('button', { name: m.history_opened() }))
    expect(current()).toBe(m.history_opened())
    // The step is not lost, and going back made none.
    expect(states(now)).toHaveLength(2)
    expect(pixels(editor)).toBe(m.info_pixels({ width: 3000, height: 2000 }))
  })

  it('does not say how it was opened while it is not known whether that was saved', async () => {
    wideWindow(true)
    api(null, { 'GET /api/assets/a/edits': () => new Promise<Response>(() => undefined) })
    const { user } = renderApp('/photos/a')
    await openEditor(user)
    await user.keyboard('hr')
    expect(states(await screen.findByRole('region', { name: m.history_now() }))).toHaveLength(1)
  })
})
