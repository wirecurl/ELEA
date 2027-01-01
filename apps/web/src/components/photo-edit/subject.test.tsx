import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { Mask } from '@/lib/api/schema.gen'
import { MAX_MASKS } from '@/lib/masks'
import { UNEDITED } from '@/lib/photo-edit'
import { loadSubject } from '@/lib/subjects'
import { m } from '@/paraglide/messages'
import { apiError, commandsIn, json } from '@/test/api'
import { me, renderApp } from '@/test/app'
import { addMask, current, named, names, openMasks, saved, settingsFor } from '@/test/editor-masks'
import { api, edited, editorEnvironment, save, type User } from '@/test/photo-editor'

vi.mock('@/lib/subjects')

editorEnvironment()

const map = '0a'.repeat(32)
const line: Mask = { gradient: { from: [0.5, 0.1], to: [0.5, 0.4] } }
const withMasks = (...masks: Mask[]) => edited({ settings: { ...UNEDITED, masks } })
const [SUBJECT, BACKGROUND, GRADIENT] = [m.edit_mask_subject(), m.edit_mask_background(), m.edit_mask_gradient()]
const SEARCH = 'POST /api/assets/a/subject'

const server = (extra: object) => ({
  'GET /api/server': () =>
    json(200, { version: '1.0.0', needsSetup: false, passkeys: false, copying: 2, linking: 1, ...extra }),
})
const able = server({ editing: 14, subjects: true })

/** A server that answers a search when the test says so. */
function heldSearch() {
  const answers: ((answer: Response) => void)[] = []
  const handler = () => new Promise<Response>((resolve) => answers.push(resolve))
  return {
    handlers: { ...able, [SEARCH]: handler },
    answer: (response: Response) => act(async () => answers.shift()?.(response)),
  }
}

const button = (editor: HTMLElement, name: string) => within(editor).getByRole('button', { name })
const says = (editor: HTMLElement, text: string) => within(editor).queryByText(text, { exact: false }) !== null
const isSearching = (editor: HTMLElement) => says(editor, m.edit_subject_searching())
const searches = (calls: { path: string }[]) => calls.filter(({ path }) => path === '/api/assets/a/subject')

async function openMenu(user: User, editor: HTMLElement, joining?: string) {
  await user.click(button(editor, m.edit_mask_add()))
  if (joining) await user.click(await screen.findByRole('menuitem', { name: joining }))
  await screen.findByRole('menuitem', { name: GRADIENT })
}
const entry = (name: string) => screen.queryByRole('menuitem', { name: new RegExp(`^${name}`) })
async function join(user: User, editor: HTMLElement, joining: string, kind: string) {
  await openMenu(user, editor, joining)
  await user.click(screen.getByRole('menuitem', { name: kind }))
}

beforeEach(() => {
  vi.mocked(loadSubject)
    .mockReset()
    .mockResolvedValue({ width: 1, height: 1, cells: Uint8Array.of(255) })
})

describe('the subject of a photo in the editor', () => {
  it('becomes a mask, as one step', async () => {
    const calls = api(null, { ...able, [SEARCH]: () => json(200, { map }) })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, SUBJECT)
    await waitFor(() => expect(names(editor)).toEqual([named(SUBJECT, 1)]))
    expect(isSearching(editor)).toBe(false)
    expect(
      within(editor)
        .getByText(m.history_mask_added({ name: SUBJECT }))
        .closest('[aria-live]'),
    ).toBeTruthy()
    // There is nothing to drag.
    expect(within(editor).queryByRole('slider', { name: m.edit_mask_move() })).toBeNull()
    fireEvent.change(within(settingsFor(editor, named(SUBJECT, 1))).getByRole('slider', { name: m.edit_exposure() }), {
      target: { value: '1' },
    })
    const { edit, steps } = await saved(user, editor, calls)
    expect(edit.masks).toEqual([{ subject: { map }, adjustments: { exposure: 1 } }])
    expect(steps?.[0]?.edit.masks).toEqual([{ subject: { map } }])
  })

  it('leaves the rest as the background, and is looked for only once', async () => {
    const calls = api(null, { ...able, [SEARCH]: () => json(200, { map }) })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, BACKGROUND)
    await waitFor(() => expect(names(editor)).toEqual([named(BACKGROUND, 1)]))
    const invert = within(editor).getByRole('button', { name: m.edit_mask_invert() })
    expect(invert.getAttribute('aria-pressed'), 'its name says it').toBe('false')
    await user.click(invert)
    expect(names(editor)).toEqual([named(SUBJECT, 1)])
    expect(invert.getAttribute('aria-pressed')).toBe('false')
    await user.click(invert)
    expect(names(editor)).toEqual([named(BACKGROUND, 1)])
    await addMask(user, editor, SUBJECT)
    expect(names(editor)).toEqual([named(BACKGROUND, 1), named(SUBJECT, 1)])
    expect(searches(calls)).toHaveLength(1)
    const { edit } = await saved(user, editor, calls)
    expect(edit.masks).toEqual([{ subject: { map }, inverted: true }, { subject: { map } }])
  })

  it('is a further shape, too, which taking away and leaving only within need no background for', async () => {
    const calls = api(withMasks(line), { ...able, [SEARCH]: () => json(200, { map }) })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    for (const joining of [m.edit_shape_subtract(), m.edit_shape_within()]) {
      await openMenu(user, editor, joining)
      expect(entry(SUBJECT)).toBeTruthy()
      expect(entry(BACKGROUND)).toBeNull()
      await user.keyboard('{Escape}')
    }
    await join(user, editor, m.edit_shape_add(), BACKGROUND)
    const list = await within(editor).findByRole('list', { name: m.edit_shapes() })
    await join(user, editor, m.edit_shape_within(), SUBJECT)
    const name = (joining: string, kind: string) => m.edit_shape_name({ joining, kind })
    expect(
      within(list)
        .getAllByRole('button')
        .map(({ textContent }) => textContent),
    ).toEqual([GRADIENT, name(m.edit_shape_add(), BACKGROUND), name(m.edit_shape_within(), SUBJECT)])
    const { edit } = await saved(user, editor, calls)
    expect(edit.masks?.[0]?.parts).toEqual([
      { subject: { map }, inverted: true },
      { subject: { map }, subtracts: true, inverted: true },
    ])
  })

  it('can be given up, by its button and by undoing', async () => {
    const { handlers, answer } = heldSearch()
    const calls = api(null, handlers)
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, SUBJECT)
    expect(isSearching(editor)).toBe(true)
    await user.click(button(editor, m.edit_subject_cancel()))
    expect(isSearching(editor)).toBe(false)
    // The focus stays in the editor.
    expect(document.activeElement).toBe(editor.querySelector('[tabindex="-1"]'))
    await answer(json(200, { map }))
    expect(names(editor)).toEqual([])

    await addMask(user, editor, SUBJECT)
    await user.click(button(editor, m.edit_undo()))
    expect(isSearching(editor)).toBe(false)
    await answer(json(200, { map }))
    expect(names(editor)).toEqual([])
    expect(searches(calls)).toHaveLength(2)
  })

  it('comes to nothing once the editor is closed', async () => {
    const { handlers, answer } = heldSearch()
    const calls = api(null, handlers)
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, SUBJECT)
    await user.click(button(editor, m.ui_cancel()))
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.edit_title() })).toBeNull())
    const again = await openMasks(user)
    await answer(json(200, { map }))
    expect(names(again)).toEqual([])
    expect(isSearching(again)).toBe(false)
    expect(searches(calls)).toHaveLength(1)
  })

  it.each([
    ['none', () => json(200, { map: null }), m.edit_subject_none(), false],
    ['a model that is not there yet', () => apiError(409, 'model_not_ready'), m.error_model_not_ready(), true],
    ['too many others', () => apiError(429, 'too_many_subjects'), m.error_too_many_subjects(), true],
    ['a failure', () => apiError(503, 'subject_failed'), m.error_subject_failed(), true],
    ['too little memory', () => apiError(503, 'not_enough_memory'), m.error_not_enough_memory(), false],
    ['no connection', () => Promise.reject(new TypeError('offline')), m.error_network(), true],
    ['no such photo', () => apiError(404, 'asset_not_found'), m.error_asset_not_found(), false],
  ])('says so when there is %s', async (_, refusal, words, canRetry) => {
    let answer: () => Response | Promise<Response> = refusal
    api(null, { ...able, [SEARCH]: () => answer() })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, BACKGROUND)
    await waitFor(() => expect(says(editor, words)).toBe(true))
    expect(isSearching(editor)).toBe(false)
    expect(names(editor)).toEqual([])
    const retry = within(editor).queryByRole('button', { name: m.error_retry() })
    expect(retry !== null).toBe(canRetry)
    if (retry) {
      answer = () => json(200, { map })
      await user.click(retry)
      await waitFor(() => expect(names(editor)).toEqual([named(BACKGROUND, 1)]))
    } else await user.click(within(editor).getAllByRole('button', { name: m.ui_close() }).at(-1) ?? editor)
    expect(says(editor, words)).toBe(false)
  })

  it('is no longer offered once it was turned off', async () => {
    let subjects = true
    api(null, {
      'GET /api/server': () => server({ editing: 14, subjects })['GET /api/server'](),
      [SEARCH]: () => {
        subjects = false
        return apiError(409, 'subjects_disabled')
      },
    })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, SUBJECT)
    await waitFor(() => expect(button(editor, m.edit_mask_add())).toBeTruthy())
    await waitFor(async () => {
      await openMenu(user, editor)
      const gone = entry(SUBJECT) === null
      await user.keyboard('{Escape}')
      expect(gone).toBe(true)
    })
  })

  it.each([
    ['nobody on an older server', { editing: 13, subjects: true }, true, 'none'],
    ['nobody but admins while it is off', { editing: 14, subjects: false }, false, 'none'],
    ['admins, who can turn it on', { editing: 14, subjects: false }, true, 'hint'],
    ['admins of a server that does not say', { editing: 14 }, true, 'hint'],
    ['everybody while it is on', { editing: 14, subjects: true }, false, 'both'],
  ])('is shown to %s', async (_, info, isAdmin, shown) => {
    api(withMasks(line), { ...server(info), 'GET /api/me': () => json(200, { ...me, isAdmin }) })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await openMenu(user, editor)
    expect(entry(BACKGROUND) !== null).toBe(shown === 'both')
    expect(entry(SUBJECT) !== null).toBe(shown !== 'none')
    expect(entry(SUBJECT)?.getAttribute('aria-disabled') === 'true').toBe(shown === 'hint')
    expect(entry(SUBJECT)?.textContent?.includes(m.edit_subject_off()) ?? false).toBe(shown === 'hint')
    if (shown === 'both') return
    await user.keyboard('{Escape}')
    await openMenu(user, editor, m.edit_shape_add())
    expect(entry(SUBJECT)).toBeNull()
  })

  it('serves further masks of a photo that has it, whatever the server finds now', async () => {
    const calls = api(withMasks({ subject: { map } }), server({ editing: 14, subjects: false }))
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, BACKGROUND)
    expect(names(editor)).toEqual([named(SUBJECT, 1), named(BACKGROUND, 1)])
    expect(searches(calls)).toHaveLength(0)
  })

  it('leaves the sky of a photo as it is and offers none', async () => {
    const sky = { subject: { map: '5b'.repeat(32), kind: 'sky' as const } }
    const calls = api(withMasks(sky, { ...sky, inverted: true }), { ...able, [SEARCH]: () => json(200, { map }) })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    const ofSky = [named(m.edit_mask_sky(), 1), named(m.edit_mask_around_sky(), 1)]
    expect(names(editor)).toEqual(ofSky)
    await openMenu(user, editor)
    expect([entry(m.edit_mask_sky()), entry(m.edit_mask_around_sky())]).toEqual([null, null])
    await user.keyboard('{Escape}')
    // A mask is of one subject.
    await openMenu(user, editor, m.edit_shape_add())
    expect([entry(SUBJECT), entry(BACKGROUND)]).toEqual([null, null])
    await user.keyboard('{Escape}')
    await addMask(user, editor, SUBJECT)
    await waitFor(() => expect(names(editor)).toEqual([...ofSky, named(SUBJECT, 1)]))
    expect((await saved(user, editor, calls)).edit.masks).toMatchObject([
      sky,
      { ...sky, inverted: true },
      { subject: { map } },
    ])
  })

  it('has no room beside two others', async () => {
    const other = (name: string): Mask => ({ subject: { map: name.repeat(32), kind: 'sky' } })
    api(withMasks(other('5b'), other('5c')), able)
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await openMenu(user, editor)
    expect([entry(SUBJECT), entry(BACKGROUND)]).toEqual([null, null])
  })

  it('waits until nothing is held that is about another mask', async () => {
    const { handlers, answer } = heldSearch()
    api(withMasks(line), handlers)
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, SUBJECT)
    fireEvent.pointerDown(editor, { pointerId: 1 })
    await answer(json(200, { map }))
    expect(names(editor)).toEqual([named(GRADIENT, 1)])
    fireEvent.pointerUp(editor, { pointerId: 1 })
    expect(names(editor)).toEqual([named(GRADIENT, 1), named(SUBJECT, 1)])
    expect(current(editor)).toBe(named(SUBJECT, 1))
  })

  it('is dropped as a shape once another mask is chosen', async () => {
    const { handlers, answer } = heldSearch()
    api(withMasks(line, line), handlers)
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await join(user, editor, m.edit_shape_add(), SUBJECT)
    expect(isSearching(editor)).toBe(true)
    await user.click(button(editor, named(GRADIENT, 2)))
    expect(isSearching(editor)).toBe(false)
    await answer(json(200, { map }))
    expect(within(editor).queryByRole('list', { name: m.edit_shapes() })).toBeNull()
  })

  it('is not tried again for another mask than it was looked for', async () => {
    api(withMasks(line, line), { ...able, [SEARCH]: () => apiError(503, 'subject_failed') })
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await join(user, editor, m.edit_shape_add(), SUBJECT)
    await waitFor(() => expect(says(editor, m.error_subject_failed())).toBe(true))
    await user.click(button(editor, named(GRADIENT, 2)))
    expect(says(editor, m.error_subject_failed())).toBe(false)
  })

  it('says when there is no room for it any more', async () => {
    const { handlers, answer } = heldSearch()
    const calls = api(withMasks(...Array.from({ length: MAX_MASKS - 1 }, () => line)), handlers)
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await addMask(user, editor, SUBJECT)
    await addMask(user, editor, GRADIENT)
    await answer(json(200, { map }))
    expect(names(editor)).toHaveLength(MAX_MASKS)
    expect(says(editor, m.edit_masks_most({ count: MAX_MASKS }))).toBe(true)
    expect((await saved(user, editor, calls)).edit.masks?.some(({ subject }) => subject)).toBe(false)
  })

  it('holds saving only as a shape of a mask that may do something', async () => {
    const { handlers, answer } = heldSearch()
    const calls = api(withMasks({ ...line, adjustments: { exposure: 1 } }), handlers)
    const { user } = renderApp('/photos/a')
    const editor = await openMasks(user)
    await join(user, editor, m.edit_shape_subtract(), SUBJECT)
    await save(user, editor)
    expect(commandsIn(calls)).toHaveLength(0)
    await answer(json(200, { map }))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(commandsIn(calls)[0]).toMatchObject({
      edit: { masks: [{ parts: [{ subject: { map }, subtracts: true }] }] },
    })
  })
})
