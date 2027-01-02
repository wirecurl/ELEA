import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Mask, PhotoPerson } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { loadSubject } from '@/lib/subjects'
import { m } from '@/paraglide/messages'
import { apiError, commandsIn, json } from '@/test/api'
import { me, renderApp } from '@/test/app'
import { addMask, named, names, openMasks, saved } from '@/test/editor-masks'
import { api, edited, editorEnvironment, save, type User } from '@/test/photo-editor'

vi.mock('@/lib/subjects')

editorEnvironment()

const PERSON = m.edit_mask_person()
const AROUND = m.edit_mask_around_person()
const SEARCH = 'POST /api/assets/a/persons'
const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] } }
const withMasks = (...masks: Mask[]) => edited({ settings: { ...UNEDITED, masks } })

/** As wide as a fifth of the photo each, from the left. */
const person = (index: number): PhotoPerson => ({
  map: `${index}a`.repeat(32),
  left: 0.1 + 0.3 * index,
  top: 0.2,
  width: 0.2,
  height: 0.6,
})
const [anyone, another, third] = [0, 1, 2].map(person)
const three = [anyone, another, third]
const of = ({ map }: PhotoPerson): Mask => ({ subject: { map, kind: 'person' } })

const server = (extra: object = {}) => ({
  // The editor looks for a sky by itself.
  'POST /api/assets/a/subject?kind=sky': () => json(200, { map: null }),
  'GET /api/server': () =>
    json(200, {
      version: '1.0.0',
      needsSetup: false,
      passkeys: false,
      copying: 2,
      linking: 1,
      editing: 16,
      subjects: true,
      sky: true,
      persons: true,
      ...extra,
    }),
})
const finds = (...persons: PhotoPerson[]) => ({ ...server(), [SEARCH]: () => json(200, { persons }) })

const says = (editor: HTMLElement, text: string) => within(editor).queryByText(text, { exact: false }) !== null
const LIST = { name: m.edit_persons_list({ count: 3 }) }
const choice = (editor: HTMLElement) => within(editor).queryByRole('toolbar', LIST)
const open = (editor: HTMLElement) => within(editor).findByRole('toolbar', LIST)
const entry = (name: string) => screen.queryByRole('menuitem', { name: new RegExp(`^${name}`) })
const around = (number: number) => m.edit_mask_around_person_name({ number })
const openMenu = async (user: User, editor: HTMLElement) => {
  await user.click(within(editor).getByRole('button', { name: m.edit_mask_add() }))
  await screen.findByRole('menuitem', { name: m.edit_mask_gradient() })
}
const nameOf = (letter: string, place: string) => m.edit_persons_name({ letter, place })
const pick = async (editor: HTMLElement, letter: string) => {
  const name = new RegExp(`^${m.edit_persons_name({ letter, place: '' })}`)
  fireEvent.click(within(await open(editor)).getByRole('button', { name }))
}
const openPart = (user: User, editor: HTMLElement, name: string) =>
  user.click(within(editor).getByRole('tab', { name }))

beforeEach(() => {
  // Each of them is in the cells of their frame.
  vi.mocked(loadSubject)
    .mockReset()
    .mockImplementation(async (_, map) => {
      const [width, height] = [30, 20]
      const first = 3 + 9 * Number(map[0])
      const cells = Uint8Array.from({ length: width * height }, (__, cell) => {
        const column = cell % width
        return column >= first && column < first + 6 ? 255 : 0
      })
      return { width, height, cells }
    })
})

describe('the persons of a photo in the editor', () => {
  it('are offered from left to right, and the chosen one becomes a mask as one step', async () => {
    const calls = api(null, finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, PERSON)
    const all = within(await open(editor)).getAllByRole('button')
    expect(all.map((button) => button.getAttribute('aria-label'))).toEqual([
      nameOf('A', m.edit_persons_left()),
      nameOf('B', m.edit_persons_middle()),
      nameOf('C', m.edit_persons_right()),
    ])
    expect(says(editor, m.edit_persons_choose())).toBe(true)
    expect(says(editor, m.edit_persons_limit())).toBe(true)
    expect(names(editor), 'nothing before one is chosen').toEqual([])
    await user.click(all[1])
    expect(names(editor)).toEqual([named(PERSON, 1)])
    expect(choice(editor)).toBeNull()
    expect(says(editor, m.history_mask_added({ name: PERSON }))).toBe(true)
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.masks).toEqual([of(another)])
    expect(steps).toHaveLength(1)
  })

  it('can be left out of a mask, and the same search serves one after the other', async () => {
    const calls = api(null, finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, AROUND)
    await open(editor)
    expect(says(editor, m.edit_persons_leave())).toBe(true)
    await pick(editor, 'C')
    await addMask(user, editor, PERSON)
    await pick(editor, 'A')
    // Two persons, each with a number of their own.
    expect(names(editor)).toEqual([around(1), named(PERSON, 2)])
    expect((await saved(user, editor, calls)).edit.masks).toEqual([{ ...of(third), inverted: true }, of(anyone)])
  })

  it('are chosen with the keyboard alone, where Escape leaves only the choice', async () => {
    api(null, finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, PERSON)
    const all = within(await open(editor)).getAllByRole('button')
    await waitFor(() => expect(document.activeElement).toBe(all[0]))
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(document.activeElement).toBe(all[1]))
    expect(all.map((button) => button.hasAttribute('data-pointed'))).toEqual([false, true, false])
    await user.keyboard('{Escape}')
    expect(choice(editor)).toBeNull()
    expect(editor.isConnected, 'the editor stays').toBe(true)
    expect(names(editor)).toEqual([])
    expect(document.activeElement).toBe(editor.querySelector('[tabindex="-1"]'))

    await addMask(user, editor, PERSON)
    await open(editor)
    await user.keyboard('{ArrowRight}{ArrowRight}{Enter}')
    expect(names(editor)).toEqual([named(PERSON, 1)])
  })

  it('are given up by undoing and by the button', async () => {
    api(null, finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    for (const name of [m.edit_undo(), m.edit_persons_stop()]) {
      await addMask(user, editor, PERSON)
      await open(editor)
      await user.click(within(editor).getByRole('button', { name }))
      expect(choice(editor)).toBeNull()
    }
    expect(names(editor)).toEqual([])
  })

  it('follow the photo once that is mirrored', async () => {
    const calls = api(edited({ settings: { ...UNEDITED, mirrored: true } }), finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, PERSON)
    await pick(editor, 'A')
    expect((await saved(user, editor, calls)).edit.masks).toEqual([of(third)])
  })

  it.each([
    ['nobody', [], m.edit_persons_none()],
    ['only one', [anyone], m.edit_persons_one()],
  ])('are not to be chosen from when there is %s', async (_, persons, words) => {
    api(null, finds(...persons))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, PERSON)
    await waitFor(() => expect(says(editor, words)).toBe(true))
    expect(choice(editor)).toBeNull()
    expect(names(editor)).toEqual([])
  })

  it.each([
    ['409', 'model_not_ready', m.error_persons_not_ready(), true],
    ['409', 'subjects_disabled', m.error_persons_disabled(), false],
    ['429', 'too_many_subjects', m.error_too_many_persons(), true],
    ['503', 'not_enough_memory', m.error_persons_memory(), false],
    ['503', 'subject_failed', m.error_persons_failed(), true],
  ])('say what went wrong with %s %s', async (status, code, words, canRetry) => {
    api(null, { ...server(), [SEARCH]: () => apiError(Number(status), code) })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, PERSON)
    await waitFor(() => expect(says(editor, words)).toBe(true))
    expect(within(editor).queryByRole('button', { name: m.error_retry() }) !== null).toBe(canRetry)
  })

  it.each([
    ['nobody on an older server', { editing: 15, persons: undefined }, true, 'none'],
    ['admins where the models are missing', { sky: false, persons: false }, true, 'hint'],
    ['nobody else there', { sky: false, persons: false }, false, 'none'],
    ['nobody while it is off', { subjects: false, sky: false, persons: false }, true, 'none'],
    ['everybody while it is on', {}, false, 'both'],
  ])('are shown to %s', async (_, info, isAdmin, shown) => {
    api(null, { ...finds(...three), ...server(info), 'GET /api/me': () => json(200, { ...me, isAdmin }) })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await openMenu(user, editor)
    expect(entry(PERSON) !== null).toBe(shown !== 'none')
    expect(entry(AROUND) !== null).toBe(shown === 'both')
    expect(entry(PERSON)?.textContent?.includes(m.edit_sky_off()) ?? false).toBe(shown === 'hint')
  })
})

describe('the persons on the photo', () => {
  /** The photo is 976 pixels wide in a stage of 1000 × 800. */
  const WIDE = 976
  const at = (x: number, y: number, pointerType = 'mouse') => ({
    pointerId: 1,
    pointerType,
    button: 0,
    clientX: 12 + x * WIDE,
    clientY: 400 + (y - 1 / 3) * WIDE,
  })
  const layerOf = (editor: HTMLElement) => {
    const layer = [...editor.querySelectorAll<HTMLElement>('[aria-hidden]')].find((element) =>
      element.querySelector(':scope > div > canvas.text-mask'),
    )
    if (!layer) throw new Error('no persons on the photo')
    return layer
  }
  const begin = async (user: User) => {
    const editor = await openMasks(user)
    await addMask(user, editor, PERSON)
    const list = await open(editor)
    await waitFor(() => expect(layerOf(editor).querySelectorAll('canvas')).toHaveLength(3))
    const pointed = () =>
      within(list)
        .getAllByRole('button')
        .findIndex((button) => button.hasAttribute('data-pointed'))
    return { editor, layer: layerOf(editor), pointed }
  }

  it('show who the pointer is on, and a tap chooses them', async () => {
    const calls = api(null, finds(...three))
    const { user } = renderApp('/photos/a')
    const { editor, layer, pointed } = await begin(user)
    expect([...layer.querySelectorAll('span')].map(({ textContent }) => textContent)).toEqual(['A', 'B', 'C'])
    fireEvent.pointerMove(layer, at(0.5, 0.3))
    expect(pointed()).toBe(1)
    fireEvent.pointerMove(layer, at(0.35, 0.3))
    expect(pointed(), 'nobody is between them').toBe(-1)
    fireEvent.pointerDown(layer, at(0.35, 0.3))
    fireEvent.pointerUp(layer, at(0.35, 0.3))
    expect(choice(editor), 'a tap beside them is for nothing').toBeTruthy()
    fireEvent.pointerDown(layer, at(0.8, 0.3, 'touch'))
    fireEvent.pointerUp(layer, at(0.8, 0.3, 'touch'))
    expect(choice(editor)).toBeNull()
    expect((await saved(user, editor, calls)).edit.masks).toEqual([of(third)])
  })

  it('are not chosen by a drag', async () => {
    api(null, finds(...three))
    const { user } = renderApp('/photos/a')
    const { editor, layer } = await begin(user)
    fireEvent.pointerDown(layer, at(0.5, 0.3))
    fireEvent.pointerMove(layer, at(0.5, 0.5))
    fireEvent.pointerUp(layer, at(0.5, 0.5))
    expect(choice(editor)).toBeTruthy()
  })

  it('leave those without room alone', async () => {
    api(withMasks({ subject: { map: '5b'.repeat(32), kind: 'sky' } }, of(another)), finds(...three))
    const { user } = renderApp('/photos/a')
    const { editor, layer, pointed } = await begin(user)
    fireEvent.pointerMove(layer, at(0.8, 0.3))
    expect(pointed()).toBe(-1)
    fireEvent.pointerDown(layer, at(0.8, 0.3))
    fireEvent.pointerUp(layer, at(0.8, 0.3))
    expect(choice(editor)).toBeTruthy()
  })

  it('can be chosen from the list while it is not known where they are', async () => {
    vi.mocked(loadSubject).mockRejectedValue(new Error('offline'))
    api(null, finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, PERSON)
    await pick(editor, 'B')
    expect(names(editor)).toEqual([named(PERSON, 1)])
  })
})

describe('how many persons masks can be of', () => {
  const sky: Mask = { subject: { map: '5b'.repeat(32), kind: 'sky' } }

  it('is said in the menu when there is no room', async () => {
    api(withMasks(sky, { subject: { map: '6b'.repeat(32) } }), finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await openMenu(user, editor)
    expect(entry(PERSON)?.getAttribute('aria-disabled')).toBe('true')
    expect(entry(PERSON)?.textContent).toContain(m.edit_subjects_most())
    expect(entry(AROUND)).toBeNull()
  })

  it('leaves only those with a mask to choose from once there are two', async () => {
    const calls = api(withMasks(sky, of(another)), finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, AROUND)
    const all = within(await open(editor)).getAllByRole('button')
    expect(all.map((button) => button.getAttribute('aria-disabled') === 'true')).toEqual([true, false, true])
    expect(says(editor, m.edit_persons_full())).toBe(true)
    fireEvent.click(all[0])
    expect(names(editor)).toHaveLength(2)
    fireEvent.click(all[1])
    expect(names(editor).slice(1)).toEqual([named(PERSON, 1), around(1)])
    expect((await saved(user, editor, calls)).edit.masks).toEqual([
      sky,
      of(another),
      { ...of(another), inverted: true },
    ])
  })

  it('is one in a mask, which a person can be a further shape of', async () => {
    const calls = api(withMasks(line), finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const join = async () => {
      await openMenu(user, editor)
      await user.click(screen.getByRole('menuitem', { name: m.edit_shape_within() }))
      await waitFor(() => expect(entry(PERSON)).toBeTruthy())
    }
    await join()
    expect(entry(AROUND)).toBeNull()
    await user.click(screen.getByRole('menuitem', { name: PERSON }))
    await pick(editor, 'B')
    await join()
    expect(entry(PERSON)?.getAttribute('aria-disabled')).toBe('true')
    expect(entry(PERSON)?.textContent).toContain(m.edit_subject_other())
    await user.keyboard('{Escape}')
    expect((await saved(user, editor, calls)).edit.masks?.[0]?.parts).toEqual([
      { ...of(another), subtracts: true, inverted: true },
    ])
  })
})

describe('the choice of a person', () => {
  const contrast = (editor: HTMLElement) =>
    within(editor).getByRole<HTMLInputElement>('slider', { name: m.edit_contrast() })
  const undo = (user: User, editor: HTMLElement) =>
    user.click(within(editor).getByRole('button', { name: m.edit_undo() }))

  it('is given up with the masks, so that undoing is for what shows', async () => {
    api(null, finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await openPart(user, editor, m.edit_light())
    fireEvent.change(contrast(editor), { target: { value: '5' } })
    await openPart(user, editor, m.edit_masks())
    await addMask(user, editor, PERSON)
    await open(editor)
    await openPart(user, editor, m.edit_light())
    await undo(user, editor)
    expect(contrast(editor).value).toBe('0')
    await openPart(user, editor, m.edit_masks())
    expect(choice(editor)).toBeNull()
  })

  it('does not come once the masks were left while the persons were looked for', async () => {
    const answers: ((answer: Response) => void)[] = []
    api(null, { ...server(), [SEARCH]: () => new Promise<Response>((resolve) => answers.push(resolve)) })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await openPart(user, editor, m.edit_light())
    fireEvent.change(contrast(editor), { target: { value: '5' } })
    await openPart(user, editor, m.edit_masks())
    await addMask(user, editor, PERSON)
    // The editor looks for them by itself as well.
    await waitFor(() => expect(answers).toHaveLength(2))
    await openPart(user, editor, m.edit_light())
    await act(async () => answers.forEach((answer) => answer(json(200, { persons: three }))))
    await undo(user, editor)
    expect(contrast(editor).value).toBe('0')
    await openPart(user, editor, m.edit_masks())
    expect(choice(editor)).toBeNull()
    expect(says(editor, m.edit_persons_searching())).toBe(false)
  })

  it('goes with the mask it is a shape for', async () => {
    api(withMasks(line, line), finds(...three))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await openMenu(user, editor)
    await user.click(screen.getByRole('menuitem', { name: m.edit_shape_add() }))
    await user.click(await screen.findByRole('menuitem', { name: PERSON }))
    await open(editor)
    await user.click(within(editor).getByRole('button', { name: named(m.edit_mask_gradient(), 2) }))
    expect(choice(editor)).toBeNull()
  })

  it('does not keep anyone from saving', async () => {
    const answers: ((answer: Response) => void)[] = []
    const calls = api(withMasks({ ...line, adjustments: { exposure: 1 } }), {
      ...server(),
      [SEARCH]: () => new Promise<Response>((resolve) => answers.push(resolve)),
    })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    fireEvent.change(within(editor).getByRole('slider', { name: m.edit_contrast() }), { target: { value: '5' } })
    await openMenu(user, editor)
    await user.click(screen.getByRole('menuitem', { name: m.edit_shape_add() }))
    await user.click(await screen.findByRole('menuitem', { name: PERSON }))
    await save(user, editor)
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    await act(async () => answers.shift()?.(json(200, { persons: three })))
  })

  it('keeps the masks of persons as they are for whom the server finds none', async () => {
    const calls = api(withMasks(of(anyone), line), server({ persons: false, sky: false, subjects: false }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    expect(names(editor)).toEqual([named(PERSON, 1), named(m.edit_mask_gradient(), 1)])
    await user.click(within(editor).getByRole('button', { name: m.edit_mask_invert() }))
    expect(names(editor)[0]).toBe(around(1))
    expect((await saved(user, editor, calls)).edit.masks?.[0]).toEqual({ ...of(anyone), inverted: true })
  })
})
