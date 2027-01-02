import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Mask } from '@/lib/api/schema.gen'
import { smallPicture } from '@/lib/color/painter'
import { type Laying, withImprovement } from '@/lib/improvements'
import { MAX_MASKS, tidyMask } from '@/lib/masks'
import { UNEDITED } from '@/lib/photo-edit'
import { loadSubject } from '@/lib/subjects'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, json } from '@/test/api'
import { me, renderApp } from '@/test/app'
import { addMask, current, named, names, saved } from '@/test/editor-masks'
import { api, edited, editorEnvironment, openEditor, type User, viewer } from '@/test/photo-editor'

vi.mock('@/lib/subjects')
vi.mock('@/lib/color/painter', async (original) => ({
  ...(await original<typeof import('@/lib/color/painter')>()),
  smallPicture: vi.fn(),
}))

editorEnvironment()

const map = '5b'.repeat(32)
const SEARCH = 'POST /api/assets/a/subject?kind=sky'
const sky: Mask = { subject: { map, kind: 'sky' } }
const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] }, adjustments: { contrast: 20 } }
const of = (name: string, kind: 'subject' | 'person'): Mask => ({ subject: { map: name.repeat(32), kind } })
const withMasks = (...masks: Mask[]) => edited({ settings: { ...UNEDITED, masks } })

const server = (extra: object) => ({
  'GET /api/server': () =>
    json(200, { version: '1.0.0', needsSetup: false, passkeys: false, copying: 2, linking: 1, ...extra }),
})
const able = server({ editing: 16, subjects: true, sky: true })
const finds = { ...able, [SEARCH]: () => json(200, { map }) }
const admin = { 'GET /api/me': () => json(200, { ...me, isAdmin: true }) }

const WHITE = [252, 252, 252]
const GREY = [150, 152, 155]
const PALE = [150, 180, 215]
const ORANGE = [250, 160, 60]
/** The photo is nothing but a sky of these colours, in blocks. */
function showing(...colours: number[][]) {
  const [width, height] = [12, 8]
  const data = new Uint8ClampedArray(4 * width * height)
  for (let index = 0; index < width * height; index += 1) {
    data.set(
      [...colours[(Math.floor((index % width) / 3) + Math.floor(index / width / 2)) % colours.length], 255],
      4 * index,
    )
  }
  vi.mocked(smallPicture).mockReturnValue({ data, width, height, colorSpace: 'srgb' } as ImageData)
}

const ALL = [m.edit_improve_bluer(), m.edit_improve_dramatic(), m.edit_improve_evening()]
const [BLUER, DRAMATIC, EVENING] = ALL
const chip = (editor: HTMLElement) => within(editor).queryByRole('button', { name: m.edit_improve_sky() })
const offered = (editor: HTMLElement) => {
  const group = within(editor).queryByRole('radiogroup', { name: m.edit_improve_sky() })
  return group ? within(group).getAllByRole('radio') : []
}
const tile = (editor: HTMLElement, name: string) => within(editor).getByRole('radio', { name })
const chosen = (editor: HTMLElement) =>
  offered(editor).find((entry) => entry.getAttribute('aria-checked') === 'true')?.textContent
const strength = (editor: HTMLElement) => within(editor).queryByRole('slider', { name: m.edit_look_strength() })
const valueOf = (editor: HTMLElement) => strength(editor)?.getAttribute('aria-valuenow')
const says = (editor: HTMLElement, text: string) => within(editor).queryByText(text, { exact: false }) !== null
const button = (editor: HTMLElement, name: string) => within(editor).getByRole('button', { name })
const undo = (user: User, editor: HTMLElement) => user.click(button(editor, m.edit_undo()))
const searches = (calls: ApiCall[]) => calls.filter(({ path }) => path.startsWith('/api/assets/a/subject'))
const signals = () =>
  vi
    .mocked(fetch)
    .mock.calls.filter(([path]) => typeof path === 'string' && path.startsWith('/api/assets/a/subject'))
    .map(([, init]) => init?.signal)

/** What its masks are. */
function masksOf(next: Laying, before: Mask[] = []): Mask[] {
  const made = withImprovement(before, next, { map, kind: 'sky' }, undefined)
  if (typeof made === 'string') throw new Error(made)
  return made.map(tidyMask)
}

async function openSky(user: User) {
  const editor = await openEditor(user)
  await user.click(await within(editor).findByRole('button', { name: m.edit_improve_sky() }))
  return editor
}
/** Opens it and waits until something is offered that can be chosen. */
async function openTiles(user: User) {
  const editor = await openSky(user)
  await waitFor(() => expect(says(editor, m.edit_sky_searching())).toBe(false))
  return editor
}

beforeEach(() => {
  showing(WHITE, PALE, GREY)
  vi.mocked(loadSubject)
    .mockReset()
    .mockResolvedValue({ width: 1, height: 1, cells: Uint8Array.of(255) })
})

describe('the sky in the editor', () => {
  it('is looked for once the photo is there to be edited, and not again', async () => {
    const calls = api(null, finds)
    const { user } = renderApp('/photos/a')
    await viewer()
    expect(searches(calls)).toHaveLength(0)
    const editor = await openTiles(user)
    expect(offered(editor).map(({ textContent }) => textContent)).toEqual([m.edit_look_none(), ...ALL])
    expect(chosen(editor)).toBe(m.edit_look_none())
    await user.click(button(editor, m.ui_cancel()))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    await openTiles(user)
    expect(searches(calls).map(({ path }) => path)).toEqual(['/api/assets/a/subject?kind=sky'])
  })

  it('is looked for no more once the editor is closed, and anew when it opens again', async () => {
    const answers: ((answer: Response) => void)[] = []
    const calls = api(null, { ...able, [SEARCH]: () => new Promise((resolve) => answers.push(resolve)) })
    const { user } = renderApp('/photos/a')
    const editor = await openSky(user)
    expect(says(editor, m.edit_sky_searching())).toBe(true)
    // What may come is there to be seen, but not to be chosen.
    expect(offered(editor)).toHaveLength(4)
    expect(tile(editor, BLUER).hasAttribute('data-disabled')).toBe(true)
    expect(signals()[0]?.aborted).toBe(false)
    await user.click(button(editor, m.ui_cancel()))
    await waitFor(() => expect(signals()[0]?.aborted).toBe(true))

    const again = await openSky(user)
    await waitFor(() => expect(searches(calls)).toHaveLength(2))
    await act(async () => answers[1]?.(json(200, { map })))
    await waitFor(() => expect(tile(again, BLUER).hasAttribute('data-disabled')).toBe(false))
  })

  it('does not keep anybody from editing and saving while it is looked for', async () => {
    const calls = api(null, { ...able, [SEARCH]: () => new Promise(() => undefined) })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await user.click(within(editor).getByRole('radio', { name: m.look_silver() }))
    await waitFor(() => expect(valueOf(editor)).toBe('100'))
    // An undo is about the look, not about the search.
    await undo(user, editor)
    expect(strength(editor)).toBeNull()
    await user.click(button(editor, m.edit_redo()))
    expect((await saved(user, editor, calls)).style?.adjustments?.look?.name).toBe('silver')
  })

  it('gets one improvement at a time, each tap and each drag one step', async () => {
    const calls = api(withMasks(line), finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await user.click(tile(editor, BLUER))
    expect(chosen(editor)).toBe(BLUER)
    const start = Number(valueOf(editor))
    act(() => strength(editor)?.focus())
    await user.keyboard('{ArrowLeft}{ArrowLeft}{ArrowLeft}')
    expect(valueOf(editor)).toBe(String(start - 3))
    await user.click(tile(editor, EVENING))
    expect(chosen(editor)).toBe(EVENING)
    await user.click(tile(editor, EVENING))
    expect(chosen(editor)).toBe(m.edit_look_none())
    expect(strength(editor)).toBeNull()

    await undo(user, editor)
    expect(chosen(editor)).toBe(EVENING)
    await undo(user, editor)
    expect([chosen(editor), valueOf(editor)]).toEqual([BLUER, String(start - 3)])
    await undo(user, editor)
    expect([chosen(editor), valueOf(editor)]).toEqual([BLUER, String(start)])
    await undo(user, editor)
    expect(chosen(editor)).toBe(m.edit_look_none())
    await user.click(button(editor, m.edit_redo()))
    const { edit } = await saved(user, editor, calls)
    expect(edit.masks).toEqual(masksOf({ improvement: 'bluer', strength: start }, [line]))
  })

  it('goes back to where it began, and never down to nothing', async () => {
    api(null, finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await user.click(tile(editor, DRAMATIC))
    const start = valueOf(editor)
    act(() => strength(editor)?.focus())
    await user.keyboard('{Home}')
    expect([chosen(editor), valueOf(editor)]).toEqual([DRAMATIC, '1'])
    await user.keyboard('{Delete}')
    expect(valueOf(editor)).toBe(start)
  })

  it('is improved beside the look of the photo', async () => {
    const calls = api(null, finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await user.click(tile(editor, BLUER))
    await user.click(button(editor, m.edit_improve_photo()))
    await user.click(await within(editor).findByRole('radio', { name: m.look_silver() }))
    await waitFor(() => expect(valueOf(editor)).toBe('100'))
    await user.click(button(editor, m.edit_improve_sky()))
    expect(chosen(editor)).toBe(BLUER)
    const { edit, style } = await saved(user, editor, calls)
    expect(style?.adjustments?.look?.name).toBe('silver')
    expect(edit.masks).toHaveLength(1)
  })

  it('leaves masks alone that somebody made of it, and takes the sky from them', async () => {
    const own: Mask = { ...sky, adjustments: { exposure: 0.5 } }
    const calls = api(withMasks(own), finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(chosen(editor)).toBe(m.edit_look_none())
    await user.click(tile(editor, DRAMATIC))
    await user.click(tile(editor, DRAMATIC))
    await user.click(tile(editor, BLUER))
    expect(searches(calls)).toHaveLength(0)
    const { edit } = await saved(user, editor, calls)
    expect(edit.masks?.[0]).toEqual(own)
    expect(edit.masks).toHaveLength(2)
  })

  it('tells the one that a photo has, and needs no search after it goes', async () => {
    const calls = api(withMasks(...masksOf({ improvement: 'evening', strength: 42 })), finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect([chosen(editor), valueOf(editor)]).toEqual([EVENING, '42'])
    await user.click(tile(editor, m.edit_look_none()))
    expect(offered(editor)).toHaveLength(4)
    expect(searches(calls)).toHaveLength(0)
    expect((await saved(user, editor, calls)).edit.masks ?? []).toEqual([])
  })

  it('leads to its masks, which are like all others once they are changed', async () => {
    api(withMasks(line), finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await user.click(tile(editor, EVENING))
    await user.click(button(editor, m.edit_improve_adjust()))
    await within(editor).findByRole('list', { name: m.edit_masks() })
    expect(document.activeElement).toBe(editor.querySelector('[tabindex="-1"]'))
    expect(names(editor)).toHaveLength(3)
    expect(current(editor)).toBe(named(m.edit_mask_sky(), 1))
    const region = within(editor).getByRole('region', { name: named(m.edit_mask_sky(), 1) })
    fireEvent.change(within(region).getByRole('slider', { name: m.edit_exposure() }), { target: { value: '1' } })
    await user.click(within(editor).getByRole('tab', { name: m.edit_looks() }))
    await waitFor(() => expect(chosen(editor)).toBe(m.edit_look_none()))
  })

  it('can be improved with the keyboard alone', async () => {
    api(null, finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    act(() => tile(editor, m.edit_look_none()).focus())
    await user.keyboard('{ArrowRight}{ArrowRight}')
    expect(chosen(editor)).toBe(DRAMATIC)
    await user.keyboard(' ')
    expect(chosen(editor)).toBe(m.edit_look_none())
  })

  it.each([
    ['nearly nothing but white', [WHITE], [], [m.edit_improve_white()]],
    ['glowing', [ORANGE], [], [m.edit_improve_glowing()]],
    ['clear', [PALE], [], [m.edit_improve_no_clouds(), m.edit_improve_only_blue()]],
    ['grey', [GREY, WHITE, GREY], [DRAMATIC, EVENING], [m.edit_improve_no_blue()]],
  ])('is offered only what suits one that is %s, and told why', async (_, colours, suits, reasons) => {
    showing(...colours)
    api(null, finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await waitFor(() => expect(reasons.filter((reason) => says(editor, reason))).toEqual(reasons))
    const shown = offered(editor).map(({ textContent }) => textContent)
    expect(shown.filter((name) => suits.length === 0 || name !== m.edit_look_none())).toEqual(
      suits.length > 0 ? suits : reasons.length > 1 ? [m.edit_look_none(), BLUER] : [],
    )
  })

  it('keeps what a photo has though it does not suit it', async () => {
    showing(WHITE)
    api(withMasks(...masksOf({ improvement: 'bluer', strength: 30 })), finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect([chosen(editor), valueOf(editor)]).toEqual([BLUER, '30'])
    expect(offered(editor)).toHaveLength(2)
  })

  it('may be none', async () => {
    api(null, { ...able, [SEARCH]: () => json(200, { map: null }) })
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(says(editor, m.edit_sky_none())).toBe(true)
    expect(offered(editor)).toEqual([])
    await user.click(button(editor, m.edit_improve_photo()))
    expect(within(editor).getByRole('radio', { name: m.look_silver() })).toBeTruthy()
  })

  it.each([
    ['too many others', () => apiError(429, 'too_many_subjects'), m.error_too_many_skies(), true],
    ['a failure', () => apiError(503, 'subject_failed'), m.error_sky_failed(), true],
    ['too little memory', () => apiError(503, 'not_enough_memory'), m.error_sky_memory(), false],
    ['no connection', () => Promise.reject(new TypeError('offline')), m.error_network(), true],
  ])('is not missed until somebody asks for it, when there is %s', async (_, refusal, words, mayPass) => {
    let answer: () => Response | Promise<Response> = refusal
    const calls = api(null, { ...able, [SEARCH]: () => answer() })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await waitFor(() => expect(searches(calls)).toHaveLength(1))
    expect(says(editor, words)).toBe(false)
    // Asking is a second try.
    await user.click(button(editor, m.edit_improve_sky()))
    await waitFor(() => expect(says(editor, words)).toBe(true))
    expect(searches(calls)).toHaveLength(2)
    expect(within(editor).queryByRole('button', { name: m.error_retry() }) !== null).toBe(mayPass)
    answer = () => json(200, { map })
    await user.click(mayPass ? button(editor, m.error_retry()) : button(editor, m.edit_improve_sky()))
    await waitFor(() => expect(offered(editor)).toHaveLength(4))
    expect(says(editor, words)).toBe(false)
  })

  it('can be tried again when its map cannot be loaded', async () => {
    vi.mocked(loadSubject).mockRejectedValueOnce(new Error('gone'))
    const calls = api(null, finds)
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await waitFor(() => expect(loadSubject).toHaveBeenCalled())
    await user.click(button(editor, m.edit_improve_sky()))
    await waitFor(() => expect(offered(editor)).toHaveLength(4))
    expect(searches(calls)).toHaveLength(1)
  })

  it.each([
    ['nobody on an older server', { editing: 14, subjects: true }, true, undefined],
    ['nobody but admins', { editing: 16, subjects: false }, false, undefined],
    ['admins, who can turn it on', { editing: 16, subjects: false }, true, m.edit_improve_turn_on()],
    ['admins, who see what is missing', { editing: 16, subjects: true }, true, m.edit_improve_set_up()],
  ])('is told of while it is off to %s', async (_, info, isAdmin, link) => {
    api(null, { ...server(info), 'GET /api/me': () => json(200, { ...me, isAdmin }) })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await within(editor).findByRole('radio', { name: m.look_silver() })
    expect(chip(editor)).toBeNull()
    if (link === undefined) return expect(within(editor).queryByRole('link')).toBeNull()
    const found = await within(editor).findByRole('link', { name: link })
    expect([found.getAttribute('href'), found.getAttribute('target')]).toEqual(['/admin/subjects', '_blank'])
  })

  it('gives way to the looks when it is turned off meanwhile', async () => {
    let subjects = true
    api(null, {
      ...admin,
      'GET /api/server': () => server({ editing: 16, subjects, sky: subjects })['GET /api/server'](),
      [SEARCH]: () => {
        subjects = false
        return apiError(409, 'subjects_disabled')
      },
    })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await within(editor).findByRole('link', { name: m.edit_improve_turn_on() })
    expect(chip(editor)).toBeNull()
    expect(within(editor).getByRole('radio', { name: m.look_silver() })).toBeTruthy()
  })

  it('stays what it was found to be when the search is off', async () => {
    const calls = api(
      withMasks(...masksOf({ improvement: 'bluer', strength: 50 })),
      server({ editing: 16, subjects: false }),
    )
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await user.click(tile(editor, BLUER))
    await user.click(tile(editor, DRAMATIC))
    expect(chosen(editor)).toBe(DRAMATIC)
    expect(searches(calls)).toHaveLength(0)
  })

  it('serves the masks without another search', async () => {
    const calls = api(null, finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await user.click(within(editor).getByRole('tab', { name: m.edit_masks() }))
    await addMask(user, editor, m.edit_mask_sky())
    expect(names(editor)).toEqual([named(m.edit_mask_sky(), 1)])
    expect(searches(calls)).toHaveLength(1)
  })

  it('has no room beside two others, and is not even looked for', async () => {
    const calls = api(withMasks(of('0a', 'subject'), of('0b', 'person')), finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(says(editor, m.edit_subjects_most())).toBe(true)
    expect(offered(editor)).toEqual([])
    expect(searches(calls)).toHaveLength(0)
  })

  it('cannot get what needs more masks than there may be', async () => {
    api(withMasks(...Array.from({ length: MAX_MASKS - 1 }, () => line)), finds)
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(tile(editor, EVENING).hasAttribute('data-disabled')).toBe(true)
    expect(says(editor, m.edit_masks_most({ count: MAX_MASKS }))).toBe(true)
    await user.click(tile(editor, BLUER))
    expect(chosen(editor)).toBe(BLUER)
  })
})
