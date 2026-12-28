import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { type ApiCall, commandsIn, json } from '@/test/api'
import { renderApp } from '@/test/app'
import { IDS, labelsApi, threePhotos } from '@/test/labels'
import { withWindowLayout } from '@/test/layout'
import { withLayoutWidth } from '@/test/timeline'

let restoreWidth: () => void

beforeEach(() => {
  restoreWidth = withLayoutWidth(1000)
  withWindowLayout()
})

afterEach(() => {
  restoreWidth()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

type User = ReturnType<typeof renderApp>['user']

const tile = (id: string) =>
  waitFor(() => document.querySelector<HTMLElement>(`[data-asset-id="${id}"]`) ?? Promise.reject(new Error(id)))

async function pick(user: User, ids: readonly string[]) {
  for (const id of ids) {
    const parent = (await tile(id)).parentElement ?? document.body
    await user.click(within(parent).getByRole('button', { name: m.tile_select() }))
  }
}

const stars = (assetIds: readonly string[], rating: number | null) => ({ type: 'setRating', assetIds, rating })
const reads = (calls: ApiCall[]) => calls.filter(({ path }) => path === '/api/assets/labels').length
const done = (count: number) => m.labels_done({ count, shown: String(count) })
/** Until what was asked for has been answered and said. */
const settled = () => act(() => new Promise((resolve) => setTimeout(resolve, 20)))

describe('the digits on a selection', () => {
  it('give stars to all of it, which can be taken back', async () => {
    const labels = threePhotos()
    const calls = labelsApi(labels)
    const { user } = renderApp('/')
    await pick(user, IDS)
    await user.keyboard('5')

    expect(await screen.findByText(done(3))).toBeTruthy()
    expect(screen.getByText(m.rating_stars({ count: 5 }))).toBeTruthy()
    expect(commandsIn(calls)).toEqual([stars(IDS, 5)])
    expect(screen.getByRole('toolbar', { name: m.selection_label() })).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    expect(await screen.findByText(m.labels_undone({ count: 3, shown: '3' }))).toBeTruthy()
    expect([...labels]).toEqual([...threePhotos()])
  })

  it('take them away with 0, which does nothing and says nothing where there are none', async () => {
    const labels = threePhotos()
    const calls = labelsApi(labels)
    const { user } = renderApp('/')
    await pick(user, ['b'])
    await user.keyboard('0')
    await waitFor(() => expect(reads(calls)).toBe(1))
    await settled()
    expect(commandsIn(calls)).toEqual([])
    expect(document.querySelector('[data-sonner-toast]')).toBeNull()

    await pick(user, ['a'])
    await user.keyboard('0')
    expect(await screen.findByText(done(1))).toBeTruthy()
    expect(screen.getByText(m.rating_none())).toBeTruthy()
    expect(labels.get('a')?.rating).toBeNull()
  })

  it('leave the stars when pressed again, and say so', async () => {
    const labels = threePhotos()
    const calls = labelsApi(labels)
    const { user } = renderApp('/')
    await pick(user, ['a', 'c'])
    await user.keyboard('3')
    expect(await screen.findByText(m.labels_same())).toBeTruthy()
    expect(commandsIn(calls)).toEqual([])
    expect(labels.get('a')?.rating).toBe(3)
  })

  it('count one after the other, however long an answer takes', async () => {
    const labels = threePhotos()
    let answer = () => {}
    let asked = 0
    const calls = labelsApi(labels, {
      'POST /api/assets/labels': async () => {
        asked += 1
        const now = [labels.get('b')]
        if (asked === 1) await new Promise<void>((resolve) => (answer = resolve))
        return json(200, now)
      },
    })
    const { user } = renderApp('/')
    await pick(user, ['b'])
    await user.keyboard('12')
    await settled()
    expect(asked).toBe(1)
    answer()
    await waitFor(() => expect(commandsIn(calls)).toEqual([stars(['b'], 1), stars(['b'], 2)]))
  })

  it('do it once while held, and nothing with another key or in a field', async () => {
    const calls = labelsApi(threePhotos())
    const { user } = renderApp('/')
    await pick(user, ['b'])
    for (const modifier of ['Control', 'Alt', 'Meta']) await user.keyboard(`{${modifier}>}4{/${modifier}}`)
    await user.keyboard('678')
    const field = document.createElement('input')
    document.body.append(field)
    await user.type(field, '4')
    field.remove()
    fireEvent.keyDown(document.body, { key: '4', repeat: true })
    await settled()
    expect(reads(calls)).toBe(0)

    await user.keyboard('4')
    fireEvent.keyDown(document.body, { key: '4', repeat: true })
    expect(await screen.findByText(done(1))).toBeTruthy()
    await settled()
    expect(reads(calls)).toBe(1)
  })
})

describe('the digits on a photo', () => {
  it('act on the focused tile while nothing is picked', async () => {
    const calls = labelsApi(threePhotos())
    const { user } = renderApp('/')
    const focused = await tile('b')
    act(() => focused.focus())
    await user.keyboard('4')
    await waitFor(() => expect(commandsIn(calls)).toEqual([stars(['b'], 4)]))
  })

  it('act in the viewer, where 0 takes the stars away and leaves the zoom', async () => {
    const calls = labelsApi(threePhotos())
    const { user } = renderApp('/photos/a')
    const viewer = await screen.findByRole('dialog')
    await within(viewer).findByRole('button', { name: m.menu_more() })
    const zoomed = () => viewer.querySelector('[data-viewer-stage]')?.hasAttribute('data-zoomed')
    await user.keyboard('+0')
    expect(zoomed()).toBe(true)
    await waitFor(() => expect(commandsIn(calls)).toEqual([stars(['a'], null)]))
    await user.keyboard('5')
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    expect(commandsIn(calls).at(-1)).toEqual(stars(['a'], 5))
  })

  it('act in the viewer before the photo itself has loaded', async () => {
    const calls = labelsApi(threePhotos(), { 'GET /api/assets/a': () => new Promise(() => {}) })
    const { user } = renderApp('/photos/a')
    await screen.findByRole('dialog')
    await user.keyboard('2')
    await waitFor(() => expect(commandsIn(calls)).toEqual([stars(['a'], 2)]))
  })
})
