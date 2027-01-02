import { act, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Mask, MaskSubject, PhotoPerson } from '@/lib/api/schema.gen'
import { smallPicture } from '@/lib/color/painter'
import { loadSubject } from '@/lib/subjects'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, json } from '@/test/api'
import { renderApp } from '@/test/app'
import {
  button,
  isChecked,
  masksOf,
  offeredFor,
  says,
  server,
  strength,
  tile,
  undo,
  valueOf,
  withMasks,
} from '@/test/editor-improvements'
import { current, names, named, saved } from '@/test/editor-masks'
import { api, editorEnvironment, openEditor, type User } from '@/test/photo-editor'

vi.mock('@/lib/subjects')
vi.mock('@/lib/color/painter', async (original) => ({
  ...(await original<typeof import('@/lib/color/painter')>()),
  smallPicture: vi.fn(),
}))

editorEnvironment()

const PERSONS = 'POST /api/assets/a/persons'
const SUBJECT = 'POST /api/assets/a/subject'
const SKY = 'POST /api/assets/a/subject?kind=sky'
const people = m.edit_improve_persons()
const subject = m.edit_improve_subject()
const TILES = [m.edit_improve_brighter(), m.edit_improve_stand_out(), m.edit_improve_grey_around()]
const [BRIGHTER, STAND_OUT, GREY] = TILES
const NONE = m.edit_look_none()
const ALL = m.edit_improve_everyone()

const person = (index: number): PhotoPerson => ({
  map: `${index}a`.repeat(32),
  left: 0.1 + 0.3 * index,
  top: 0.2,
  width: 0.2,
  height: 0.6,
})
const three = [0, 1, 2].map(person)
const [ann, ben] = three.map(({ map }): MaskSubject => ({ map, kind: 'person' }))
const everyone: MaskSubject = { map: '0e'.repeat(32), kind: 'everyone' }
const sky: MaskSubject = { map: '5b'.repeat(32), kind: 'sky' }
const dog: MaskSubject = { map: '0d'.repeat(32) }
const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] }, adjustments: { contrast: 20 } }

const able = {
  ...server({ editing: 17, subjects: true, sky: true, persons: true }),
  [SKY]: () => json(200, { map: null }),
}
const finds = (persons: PhotoPerson[]) => ({
  ...able,
  [PERSONS]: () => json(200, { persons, everyone: persons.length > 1 ? everyone.map : null }),
})
const nobody = { ...finds([]), [SUBJECT]: () => json(200, { map: dog.map }) }

const chip = (editor: HTMLElement, name: string) => within(editor).queryByRole('button', { name })
const offered = (editor: HTMLElement, name = people) => offeredFor(editor, name).map(({ textContent }) => textContent)
const chosen = (editor: HTMLElement, name = people) => offeredFor(editor, name).find(isChecked)?.textContent
const who = (editor: HTMLElement) => offeredFor(editor, m.edit_improve_whom())
const choiceOf = (editor: HTMLElement) => who(editor).find(isChecked)?.getAttribute('aria-label')
const nameOf = (letter: string, place: string) => m.edit_persons_name({ letter, place })
const ANN = nameOf('A', m.edit_persons_left())
const BEN = nameOf('B', m.edit_persons_middle())
const CLEO = nameOf('C', m.edit_persons_right())
const searches = (calls: ApiCall[]) =>
  calls.map(({ path }) => path).filter((path) => /^\/api\/assets\/a\/(persons|subject(\?.*)?)$/.test(path))

async function open(user: User, name = people) {
  const editor = await openEditor(user)
  await user.click(await within(editor).findByRole('button', { name }))
  return editor
}
async function openTiles(user: User, name = people) {
  const editor = await open(user, name)
  await waitFor(() => expect(tile(editor, BRIGHTER).hasAttribute('data-disabled')).toBe(false))
  return editor
}

const DARK = [70, 55, 50]
const GREEN = [120, 170, 90]
const GREY_WALL = [150, 150, 150]
/** The left half of the photo and the right one. */
function showing(left: number[], right: number[]) {
  const [width, height] = [8, 4]
  const data = Uint8ClampedArray.from(
    Array.from({ length: width * height }, (_, index) => [...(index % width < width / 2 ? left : right), 255]).flat(),
  )
  vi.mocked(smallPicture).mockReturnValue({ data, width, height, colorSpace: 'srgb' } as ImageData)
}

beforeEach(() => {
  showing(DARK, GREEN)
  // Each of them is the left half.
  vi.mocked(loadSubject)
    .mockReset()
    .mockResolvedValue({
      width: 8,
      height: 4,
      cells: Uint8Array.from({ length: 32 }, (_, index) => (index % 8 < 4 ? 255 : 0)),
    })
})

describe('the persons of a photo in the editor', () => {
  it('are looked for after the sky, once, and the subject is not', async () => {
    const answers: ((answer: Response) => void)[] = []
    const calls = api(null, { ...finds(three), [SKY]: () => new Promise((resolve) => answers.push(resolve)) })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await waitFor(() => expect(answers).toHaveLength(1))
    expect(searches(calls)).toEqual(['/api/assets/a/subject?kind=sky'])
    await act(async () => answers[0]?.(json(200, { map: null })))
    await waitFor(() => expect(searches(calls)).toHaveLength(2))
    await user.click(button(editor, people))
    await waitFor(() => expect(tile(editor, BRIGHTER).hasAttribute('data-disabled')).toBe(false))
    expect(offered(editor)).toEqual([NONE, ...TILES])
    await user.click(button(editor, m.edit_improve_photo()))
    await user.click(button(editor, people))
    expect(searches(calls)).toEqual(['/api/assets/a/subject?kind=sky', '/api/assets/a/persons'])
  })

  it('need not wait for the sky when somebody asks, and are looked for no more once the editor closes', async () => {
    const calls = api(null, {
      ...able,
      [SKY]: () => new Promise(() => undefined),
      [PERSONS]: () => new Promise(() => undefined),
    })
    const { user } = renderApp('/photos/a')
    const editor = await open(user)
    await waitFor(() => expect(searches(calls)).toHaveLength(2))
    expect(says(editor, m.edit_persons_searching())).toBe(true)
    // What may come is there to be seen, but not to be chosen.
    expect(offered(editor)).toHaveLength(4)
    expect(tile(editor, BRIGHTER).hasAttribute('data-disabled')).toBe(true)
    await user.click(button(editor, m.ui_cancel()))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    const signals = vi
      .mocked(fetch)
      .mock.calls.filter(([path]) => typeof path === 'string' && path.endsWith('/persons'))
      .map(([, init]) => init?.signal?.aborted)
    expect(signals).toEqual([true])
  })

  it('get an improvement together, which goes over to one of them as one step', async () => {
    const calls = api(withMasks(line), finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(who(editor).map((entry) => entry.getAttribute('aria-label'))).toEqual([ALL, ANN, BEN, CLEO])
    expect(choiceOf(editor)).toBe(ALL)
    await user.click(tile(editor, BRIGHTER))
    act(() => strength(editor)?.focus())
    await user.keyboard('{ArrowRight}')
    const value = Number(valueOf(editor))
    await user.click(tile(editor, BEN))
    expect([choiceOf(editor), chosen(editor), valueOf(editor)]).toEqual([BEN, BRIGHTER, String(value)])
    await user.click(tile(editor, STAND_OUT))
    expect(chosen(editor)).toBe(STAND_OUT)

    await undo(user, editor)
    expect([choiceOf(editor), chosen(editor)]).toEqual([BEN, BRIGHTER])
    await undo(user, editor)
    expect([choiceOf(editor), chosen(editor), valueOf(editor)]).toEqual([ALL, BRIGHTER, String(value)])
    await user.click(button(editor, m.edit_redo()))
    const { edit } = await saved(user, editor, calls)
    expect(edit.masks).toEqual(masksOf({ improvement: 'brighter', strength: value }, ben, [line]))
  })

  it('lose it at the second tap, and the next one is for the same of them', async () => {
    const calls = api(null, finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await user.click(tile(editor, ANN))
    expect(chosen(editor)).toBe(NONE)
    await user.click(tile(editor, GREY))
    expect(valueOf(editor)).toBe('100')
    await user.click(tile(editor, GREY))
    expect([choiceOf(editor), chosen(editor), strength(editor)]).toEqual([ANN, NONE, null])
    await user.click(tile(editor, GREY))
    expect((await saved(user, editor, calls)).edit.masks).toEqual(
      masksOf({ improvement: 'greyAround', strength: 100 }, ann),
    )
  })

  it('are improved beside the sky and the look', async () => {
    const before = masksOf({ improvement: 'bluer', strength: 50 }, sky)
    const calls = api(withMasks(...before), finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await user.click(tile(editor, GREY))
    await user.click(button(editor, m.edit_improve_photo()))
    await user.click(await within(editor).findByRole('radio', { name: m.look_silver() }))
    await user.click(button(editor, m.edit_improve_sky()))
    expect(chosen(editor, m.edit_improve_sky())).toBe(m.edit_improve_bluer())
    await user.click(button(editor, people))
    expect(chosen(editor)).toBe(GREY)
    const { edit, style } = await saved(user, editor, calls)
    expect(style?.adjustments?.look?.name).toBe('silver')
    expect(edit.masks).toEqual(masksOf({ improvement: 'greyAround', strength: 100 }, everyone, before))
  })

  it('are nobody to choose from when there is only one', async () => {
    const calls = api(null, finds([person(1)]))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(who(editor)).toEqual([])
    await user.click(tile(editor, GREY))
    expect((await saved(user, editor, calls)).edit.masks?.[0]?.subject).toEqual(ben)
  })

  it('are improved one at a time where the server cannot draw them together', async () => {
    const calls = api(null, {
      ...finds(three),
      ...server({ editing: 16, subjects: true, sky: true, persons: true }),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(who(editor).map((entry) => entry.getAttribute('aria-label'))).toEqual([ANN, BEN, CLEO])
    expect(choiceOf(editor)).toBe(ANN)
    await user.click(tile(editor, BRIGHTER))
    expect((await saved(user, editor, calls)).edit.masks?.[0]?.subject).toEqual(ann)
  })

  it('can be chosen and improved with the keyboard alone', async () => {
    api(null, finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    act(() => tile(editor, ALL).focus())
    await user.keyboard('{ArrowRight}{ArrowRight}{Tab}{ArrowRight}')
    expect([choiceOf(editor), chosen(editor)]).toEqual([BEN, BRIGHTER])
  })

  it('tell the improvement that a photo has, and lead to its masks', async () => {
    api(withMasks(...masksOf({ improvement: 'standOut', strength: 42 }, everyone)), finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect([choiceOf(editor), chosen(editor), valueOf(editor)]).toEqual([ALL, STAND_OUT, '42'])
    await user.click(button(editor, m.edit_improve_adjust()))
    await within(editor).findByRole('list', { name: m.edit_masks() })
    expect(names(editor)).toEqual([
      named(m.edit_mask_everyone(), 1),
      `${named(m.edit_mask_around_everyone(), 1)}${m.edit_mask_dark()}`,
    ])
    expect(current(editor)).toBe(named(m.edit_mask_everyone(), 1))
  })

  it('leave masks alone that somebody made, which take the place of others', async () => {
    const own: Mask[] = [
      { subject: sky, adjustments: { exposure: -1 } },
      { subject: ben, adjustments: { exposure: 0.3 } },
    ]
    const calls = api(withMasks(...own), finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    await waitFor(() => expect(who(editor)).toHaveLength(4))
    expect(choiceOf(editor)).toBe(BEN)
    expect(who(editor).map((entry) => entry.hasAttribute('data-disabled'))).toEqual([true, true, false, true])
    expect(says(editor, m.edit_persons_full())).toBe(true)
    await user.click(tile(editor, GREY))
    expect((await saved(user, editor, calls)).edit.masks).toEqual(
      masksOf({ improvement: 'greyAround', strength: 100 }, ben, own),
    )
  })

  it('have no room beside masks of two others, and the editor says why', async () => {
    api(withMasks({ subject: sky }, { subject: dog }), finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await open(user)
    await waitFor(() => expect(says(editor, m.edit_subjects_most())).toBe(true))
    expect([who(editor), offered(editor)]).toEqual([[], []])
  })

  it.each([
    ['too many others', () => apiError(429, 'too_many_subjects'), m.error_too_many_persons(), true],
    ['a failure', () => apiError(503, 'subject_failed'), m.error_persons_failed(), true],
    ['too little memory', () => apiError(503, 'not_enough_memory'), m.error_persons_memory(), false],
    ['no connection', () => Promise.reject(new TypeError('offline')), m.error_network(), true],
  ])('are not missed until somebody asks for them, when there is %s', async (_, refusal, words, mayPass) => {
    let answer: () => Response | Promise<Response> = refusal
    const found = finds(three)
    const calls = api(null, { ...found, [PERSONS]: () => answer() })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await waitFor(() => expect(searches(calls)).toHaveLength(2))
    expect(says(editor, words)).toBe(false)
    await user.click(button(editor, people))
    await waitFor(() => expect(says(editor, words)).toBe(true))
    expect(searches(calls)).toHaveLength(3)
    expect(within(editor).queryByRole('button', { name: m.error_retry() }) !== null).toBe(mayPass)
    answer = found[PERSONS]
    await user.click(mayPass ? button(editor, m.error_retry()) : button(editor, people))
    await waitFor(() => expect(who(editor)).toHaveLength(4))
    expect(says(editor, words)).toBe(false)
  })

  it('can be tried again when a map cannot be loaded', async () => {
    vi.mocked(loadSubject).mockRejectedValueOnce(new Error('gone'))
    const calls = api(null, finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await waitFor(() => expect(loadSubject).toHaveBeenCalled())
    await user.click(button(editor, people))
    await waitFor(() => expect(offered(editor)).toHaveLength(4))
    expect(searches(calls)).toHaveLength(2)
  })

  it.each([
    ['an older server', { editing: 15, subjects: true, sky: true, persons: true }],
    ['a server without the models', { editing: 17, subjects: true, sky: true }],
  ])('are not offered by %s', async (_, info) => {
    const calls = api(null, { ...finds(three), ...server(info) })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await within(editor).findByRole('button', { name: m.edit_improve_sky() })
    expect([chip(editor, people), chip(editor, subject)]).toEqual([null, null])
    expect(searches(calls)).toEqual(['/api/assets/a/subject?kind=sky'])
  })

  it('give way to the looks when they are turned off meanwhile', async () => {
    let isOn = true
    api(null, {
      ...able,
      'GET /api/server': () => server({ editing: 17, subjects: isOn, sky: isOn, persons: isOn })['GET /api/server'](),
      [PERSONS]: () => {
        isOn = false
        return apiError(409, 'subjects_disabled')
      },
    })
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await waitFor(() => expect(chip(editor, people)).toBeNull())
    expect(within(editor).getByRole('radio', { name: m.look_silver() })).toBeTruthy()
  })

  it('keep what was made of them when the search is off', async () => {
    const calls = api(
      withMasks(...masksOf({ improvement: 'brighter', strength: 50 }, everyone)),
      server({ editing: 17, subjects: false }),
    )
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(who(editor)).toEqual([])
    await user.click(tile(editor, GREY))
    expect(chosen(editor)).toBe(GREY)
    expect(searches(calls)).toEqual([])
  })

  it('are told what does not suit them', async () => {
    showing(DARK, GREY_WALL)
    api(null, finds(three))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(offered(editor)).toEqual([NONE, BRIGHTER, STAND_OUT])
    expect(says(editor, m.edit_improve_colourless())).toBe(true)
  })

  it('may fill the photo, and still get more light', async () => {
    vi.mocked(loadSubject).mockResolvedValue({ width: 1, height: 1, cells: Uint8Array.of(255) })
    api(null, finds([person(0)]))
    const { user } = renderApp('/photos/a')
    const editor = await openTiles(user)
    expect(offered(editor)).toEqual([NONE, BRIGHTER])
    expect(says(editor, m.edit_improve_alone())).toBe(true)
  })
})

describe('the subject of a photo without persons', () => {
  it('is looked for only when somebody asks for it', async () => {
    const calls = api(null, nobody)
    const { user } = renderApp('/photos/a')
    const editor = await openEditor(user)
    await within(editor).findByRole('button', { name: subject })
    expect(chip(editor, people)).toBeNull()
    expect(searches(calls)).toHaveLength(2)
    await user.click(button(editor, subject))
    await waitFor(() => expect(offered(editor, subject)).toEqual([NONE, ...TILES]))
    expect(searches(calls).at(-1)).toBe('/api/assets/a/subject')
    await user.click(tile(editor, GREY))
    expect((await saved(user, editor, calls)).edit.masks).toEqual(
      masksOf({ improvement: 'greyAround', strength: 100 }, dog),
    )
    expect(searches(calls)).toHaveLength(3)
  })

  it('may not be clear', async () => {
    api(null, { ...nobody, [SUBJECT]: () => json(200, { map: null }) })
    const { user } = renderApp('/photos/a')
    const editor = await open(user, subject)
    await waitFor(() => expect(says(editor, m.edit_subject_none())).toBe(true))
    expect(offered(editor, subject)).toEqual([])
  })

  it('can be looked for again after a failure', async () => {
    let answer = () => apiError(503, 'subject_failed')
    const calls = api(null, { ...nobody, [SUBJECT]: () => answer() })
    const { user } = renderApp('/photos/a')
    const editor = await open(user, subject)
    await waitFor(() => expect(says(editor, m.error_subject_failed())).toBe(true))
    answer = nobody[SUBJECT]
    await user.click(button(editor, m.error_retry()))
    await waitFor(() => expect(offered(editor, subject)).toHaveLength(4))
    expect(searches(calls)).toHaveLength(4)
  })

  it('is known from a mask of it, also beside one of the sky', async () => {
    const calls = api(withMasks({ subject: sky }, { subject: dog }), nobody)
    const { user } = renderApp('/photos/a')
    const editor = await open(user, subject)
    await waitFor(() => expect(offered(editor, subject)).toHaveLength(4))
    expect(searches(calls)).toEqual(['/api/assets/a/persons'])
  })
})
