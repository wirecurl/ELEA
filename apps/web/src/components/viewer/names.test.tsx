import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, AssetEdit, AssetFace } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { m } from '@/paraglide/messages'
import { type ApiCall, apiError, applied, commandOf, commandsIn, empty, json, mockApi } from '@/test/api'
import { me, renderApp, serverApi, shellApi } from '@/test/app'
import { withResizeObserver, withWindowLayout } from '@/test/layout'
import { cutAway, face, faceId, person } from '@/test/people'
import { bucket, detail, entry, personal } from '@/test/timeline'

let laidOut: () => void

beforeEach(() => {
  withWindowLayout()
  vi.spyOn(HTMLElement.prototype, 'offsetWidth', 'get').mockReturnValue(60)
  vi.spyOn(HTMLElement.prototype, 'offsetHeight', 'get').mockReturnValue(24)
  laidOut = withResizeObserver()
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  localStorage.clear()
})

const [anna, ben] = [person(1, 'Anna'), person(2, 'Ben')]
const refTo = ({ id, name, hidden }: typeof anna) => ({ id, name, hidden })
const edited = (id: string, geometryId: string | null = id): AssetEdit => ({
  settings: { ...UNEDITED, mirrored: true },
  state: 'ready',
  rendering: { id, geometryId, width: 3000, height: 2000, size: 1_234_000 },
})
const place = (left: number, top: number, width = 0.1, height = 0.15) => ({ left, top, width, height })

/** Opens photo a, which fits 1000 by 667 in the 1000 by 800 stage, 67 from the top. */
async function open(faces: AssetFace[], extra: Partial<Asset> = {}, answer = applied) {
  const [photo, other] = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]
  let shown = detail(photo, { faces, ...extra })
  const calls = mockApi({
    ...shellApi(),
    ...serverApi,
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 2)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, [photo, other]),
    'GET /api/assets/a': () => json(200, shown),
    'GET /api/assets/b': () => json(200, detail(other, { faces: [face(9, { person: refTo(ben) })] })),
    'GET /api/people?scope=all': () => json(200, { enabled: false, people: [anna, ben], suggestionCount: 0 }),
    'GET /api/assets/a/preview': () => empty(),
    'GET /api/assets/a/video': () => new Response('x', { status: 206 }),
    'POST /api/commands': answer,
  })
  const { user, router } = renderApp('/photos/a')
  const viewer = await screen.findByRole('dialog')
  await within(viewer).findByRole('button', { name: m.menu_more() })
  return {
    calls,
    user,
    router,
    viewer,
    show: (next: AssetFace[], change: Partial<Asset> = {}) => {
      shown = detail(photo, { faces: next, ...extra, ...change })
    },
  }
}

const stageOf = (viewer: HTMLElement) => viewer.querySelector<HTMLElement>('[data-viewer-stage]') ?? viewer
const tags = () => within(screen.getByRole('toolbar', { name: m.face_tags() }))
const editor = () => screen.findByRole('application', { name: m.face_editor() })
const sent = (calls: ApiCall[]) => commandsIn(calls)
const mouse = { pointerType: 'mouse', isPrimary: true, pointerId: 1, button: 0 }
const drag = (element: Element, from: [number, number], to: [number, number]) => {
  fireEvent.pointerDown(element, { ...mouse, clientX: from[0], clientY: from[1] })
  fireEvent.pointerMove(element, { ...mouse, clientX: to[0], clientY: to[1] })
  fireEvent.pointerUp(element, { ...mouse, clientX: to[0], clientY: to[1] })
}

describe('names on a photo', () => {
  it('come and go with n and the menu, and stay for the next photos', async () => {
    const { user, router } = await open([
      face(1, { ...place(0.1, 0.3), person: refTo(anna) }),
      face(2, { ...place(0.4, 0.3), suggestion: refTo(ben) }),
      face(3, place(0.7, 0.3)),
    ])
    expect(screen.queryByRole('toolbar', { name: m.face_tags() })).toBeNull()

    await user.keyboard('n')
    expect(
      tags()
        .getAllByRole('button')
        .map((tag) => tag.getAttribute('aria-label')),
    ).toEqual(['Anna', m.people_is_this({ name: 'Ben' }), m.face_tag_unnamed({ position: '3', count: '3' })])

    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    expect(await screen.findByRole('button', { name: 'Ben' })).toBeTruthy()

    await user.click(await screen.findByRole('button', { name: m.menu_more() }))
    await user.click(await screen.findByRole('menuitem', { name: m.menu_view() }))
    // The way of the mouse into a submenu needs a layout, which happy-dom has none of.
    fireEvent.click(await screen.findByRole('menuitem', { name: m.viewer_names_hide() }))
    expect(screen.queryByRole('toolbar', { name: m.face_tags() })).toBeNull()
  })

  it('are off again in the next viewer', async () => {
    const { user, router } = await open([face(1, { ...place(0.1, 0.3), person: refTo(anna) })])
    await user.keyboard('n')
    expect(tags().getByRole('button', { name: 'Anna' })).toBeTruthy()
    await act(() => router.navigate({ to: '/' }))
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    await act(() => router.navigate({ to: '/photos/$assetId', params: { assetId: 'a' } }))
    await waitFor(() => expect(document.querySelector('[data-face-hint]')).not.toBeNull())
    expect(screen.queryByRole('toolbar', { name: m.face_tags() })).toBeNull()
  })

  it('are under their faces, as large as ever where the photo is zoomed', async () => {
    const { user } = await open([face(1, { ...place(0.45, 0.4, 0.1, 0.2), person: refTo(anna) })])
    await user.keyboard('n')
    act(laidOut)
    const tag = tags().getByRole('button', { name: 'Anna' })
    const at = () => ({ left: Number.parseFloat(tag.style.left), top: Number.parseFloat(tag.style.top) })
    // The face is 450 to 550 across and 333 to 467 down.
    expect(at().left).toBeCloseTo(470)
    expect(at().top).toBeCloseTo(466.67 + 6, 1)

    await user.keyboard('+')
    expect(at().left).toBeCloseTo(470)
    expect(at().top).toBeCloseTo(533.33 + 6, 1)
    expect(tag.className).toMatch(/transition/)
  })

  it('leave out those the zoomed photo does not show', async () => {
    const { user } = await open([
      face(1, { ...place(0.45, 0.4), person: refTo(anna) }),
      face(2, { ...place(0, 0), person: refTo(ben) }),
    ])
    await user.keyboard('n')
    expect(tags().getAllByRole('button')).toHaveLength(2)
    await user.keyboard('++')
    expect(tags().getAllByRole('button')).toHaveLength(1)
    await user.keyboard('z')
    expect(tags().getAllByRole('button')).toHaveLength(2)
  })

  it('are reached one by one with the arrow keys, which do not change the photo', async () => {
    const { user, router } = await open([
      face(2, { ...place(0.6, 0.3), person: refTo(ben) }),
      face(1, { ...place(0.1, 0.3), person: refTo(anna) }),
    ])
    await user.keyboard('n')
    act(() => tags().getByRole('button', { name: 'Anna' }).focus())
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(document.activeElement?.getAttribute('aria-label')).toBe('Ben'))
    expect(router.state.location.pathname).toBe('/photos/a')
  })

  it('open what the info offers', async () => {
    const { calls, user } = await open([
      face(1, { ...place(0.1, 0.3), person: refTo(anna) }),
      face(2, { ...place(0.5, 0.3), suggestion: refTo(ben) }),
    ])
    await user.keyboard('n')
    await user.click(tags().getByRole('button', { name: 'Anna' }))
    const items = (await screen.findAllByRole('menuitem')).map((item) => item.textContent)
    expect(items).toEqual([
      m.face_show_person({ name: 'Anna' }),
      m.person_somebody_else(),
      m.person_not_named({ name: 'Anna' }),
      m.person_use_as_cover(),
      m.face_not_a_face(),
    ])
    expect(screen.getByRole('menuitem', { name: items[0] ?? '' }).getAttribute('href')).toBe(`/people/${anna.id}`)
    await user.click(screen.getByRole('menuitem', { name: m.face_not_a_face() }))
    expect(await screen.findByText(m.face_dismissed())).toBeTruthy()

    await user.click(tags().getByRole('button', { name: m.people_is_this({ name: 'Ben' }) }))
    await user.click(await screen.findByRole('menuitem', { name: m.face_yes({ name: 'Ben' }) }))
    // The message before may still be there, on its way out.
    const assigned = (await screen.findByText(m.face_assigned({ name: 'Ben' }))).closest('li')
    if (!assigned) throw new Error('no message')
    await user.click(within(assigned).getByRole('button', { name: m.action_undo() }))
    await waitFor(() => expect(sent(calls)).toHaveLength(3))
    expect(sent(calls)).toEqual([
      { type: 'dismissFace', faceId: faceId(1) },
      { type: 'assignFaces', personId: ben.id, faces: { by: 'ids', faceIds: [faceId(2)] } },
      { type: 'undoPeopleEdit', commandId: expect.any(String) },
    ])
  })

  it('open their own menu with a right click and the menu key, not that of the photo', async () => {
    const { user } = await open([face(1, { ...place(0.1, 0.3), person: refTo(anna) })])
    const close = async () => {
      await user.keyboard('{Escape}')
      await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    }
    await user.keyboard('n')
    const tag = tags().getByRole('button', { name: 'Anna' })
    await user.pointer({ keys: '[MouseRight]', target: tag })
    expect(await screen.findByRole('menuitem', { name: m.person_use_as_cover() })).toBeTruthy()
    expect(screen.getAllByRole('menu')).toHaveLength(1)
    await close()
    act(() => tag.focus())
    await user.keyboard('{ContextMenu}')
    expect(await screen.findByRole('menuitem', { name: m.person_use_as_cover() })).toBeTruthy()
    expect(screen.getAllByRole('menu')).toHaveLength(1)
    await close()
  })

  it('leave the arrow keys to the question who it is', async () => {
    const { user, router } = await open([face(1, place(0.1, 0.3))])
    await user.keyboard('n')
    await user.click(tags().getByRole('button'))
    await user.click(await screen.findByRole('menuitem', { name: m.person_add_name() }))
    const dialog = await screen.findByRole('dialog', { name: m.person_name_title() })
    await user.type(within(dialog).getByRole('combobox'), 'Bn{ArrowLeft}e')
    expect(within(dialog).getByRole<HTMLInputElement>('combobox').value).toBe('Ben')
    expect(router.state.location.pathname).toBe('/photos/a')
  })

  it('are at the face under the mouse while they are off, and open the same menu', async () => {
    const { calls, user, viewer } = await open([
      face(1, { ...place(0.1, 0.3), person: refTo(anna) }),
      face(2, place(0.5, 0.3)),
    ])
    const hints = [...viewer.querySelectorAll('[data-face-hint]')]
    expect(hints.map((hint) => hint.textContent)).toEqual(['Anna', m.person_add_name()])
    const [tag] = within(viewer).getAllByRole('button', { name: 'Anna' })
    if (!tag) throw new Error('no tag')
    // The way through the viewer with Tab does not lead over what nobody sees.
    expect(tag.tabIndex).toBe(-1)
    await user.click(tag)
    await user.click(await screen.findByRole('menuitem', { name: m.person_not_named({ name: 'Anna' }) }))
    await waitFor(() =>
      expect(sent(calls)).toEqual([
        { type: 'rejectFaces', personId: anna.id, faces: { by: 'ids', faceIds: [faceId(1)] } },
      ]),
    )
  })

  it('ask for a name at the face under the mouse', async () => {
    const { calls, user, viewer } = await open([face(1, place(0.1, 0.3))])
    await user.click(within(viewer).getByRole('button', { name: m.person_add_name() }))
    await user.click(await screen.findByRole('menuitem', { name: m.person_add_name() }))
    const dialog = await screen.findByRole('dialog', { name: m.person_name_title() })
    await user.type(within(dialog).getByRole('combobox'), 'Carla{Enter}')
    await waitFor(() => expect(sent(calls)).toEqual([expect.objectContaining({ type: 'createPerson', name: 'Carla' })]))
  })

  it('show where somebody is while the info about them is pointed at', async () => {
    const { user, viewer } = await open([
      face(1, { ...place(0.1, 0.3), person: refTo(anna) }),
      face(2, { ...place(0.5, 0.3), person: refTo(ben) }),
    ])
    const marked = () => [...viewer.querySelectorAll('[data-marked]')].map((hint) => hint.textContent)
    await user.keyboard('i')
    const info = await screen.findByRole('complementary', { name: m.viewer_info() })
    const link = await within(info).findByRole('link', { name: 'Ben' })
    expect(marked()).toEqual([])
    await user.hover(link)
    expect(marked()).toEqual(['Ben'])
    await user.unhover(link)
    expect(marked()).toEqual([])

    act(() => link.focus())
    expect(marked()).toEqual(['Ben'])
    act(() => link.blur())
    expect(marked()).toEqual([])

    await user.hover(link)
    act(() => viewer.focus())
    await user.keyboard('i')
    await waitFor(() => expect(marked()).toEqual([]))
  })

  it('leave out faces the edit cut away', async () => {
    const { user, viewer } = await open([
      face(1, { ...place(0.1, 0.3), person: refTo(anna) }),
      face(2, { ...cutAway, person: refTo(ben) }),
    ])
    expect(viewer.querySelectorAll('[data-face-hint]')).toHaveLength(1)
    await user.keyboard('n')
    expect(
      tags()
        .getAllByRole('button')
        .map((tag) => tag.getAttribute('aria-label')),
    ).toEqual(['Anna'])
  })

  it('are gone while the photo is shown without its edit, in which the faces are elsewhere', async () => {
    const { user, viewer } = await open([face(1, { ...place(0.1, 0.3), person: refTo(anna) })], {
      edit: edited('a-1'),
    })
    const badge = within(viewer).getByRole('button', { name: `${m.viewer_edited()}: ${m.edit_compare()}` })
    await waitFor(() => expect(viewer.querySelector('img[data-viewer-original]')).toBeTruthy())
    fireEvent.load(viewer.querySelector('img[data-viewer-original]') ?? viewer)
    await user.click(badge)
    await waitFor(() => expect(viewer.querySelector('[data-face-hint]')).toBeNull())
    await user.click(badge)
    expect(viewer.querySelector('[data-face-hint]')).not.toBeNull()
    await user.keyboard('n')
    await user.keyboard('o')
    expect(screen.queryByRole('toolbar', { name: m.face_tags() })).toBeNull()
    await user.keyboard('o')
    expect(tags().getByRole('button', { name: 'Anna' })).toBeTruthy()
  })

  it('make way for the motion of a Live Photo', async () => {
    vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined)
    const { user, viewer } = await open([face(1, { person: refTo(anna) })], { livePhoto: true })
    await user.keyboard('n')
    fireEvent.click(await screen.findByRole('button', { name: m.viewer_live_play() }))
    const motion = await waitFor(() => {
      const element = viewer.querySelector('video')
      if (!element) throw new Error('no video yet')
      return element
    })
    expect(tags().getByRole('button', { name: 'Anna' }), 'until it moves').toBeTruthy()
    fireEvent.playing(motion)
    await waitFor(() => expect(screen.queryByRole('toolbar', { name: m.face_tags() })).toBeNull())
    fireEvent.ended(motion)
    expect(tags().getByRole('button', { name: 'Anna' })).toBeTruthy()
  })

  it('are not there on a video', async () => {
    const { user } = await open([], { kind: 'video' })
    // The timeline still lists it as a photo until the asset is there.
    await user.keyboard('n')
    expect(screen.queryByRole('toolbar', { name: m.face_tags() })).toBeNull()
    expect(screen.queryByRole('button', { name: m.face_add() })).toBeNull()
  })

  it('leave a tap to the tag, and a pinch over it to the photo', async () => {
    const { user, viewer } = await open([face(1, { ...place(0.4, 0.4), person: refTo(anna) })])
    await user.keyboard('n')
    const tag = tags().getByRole('button', { name: 'Anna' })
    const finger = (pointerId: number) => ({ pointerType: 'touch', isPrimary: pointerId === 1, pointerId })

    vi.useFakeTimers()
    try {
      fireEvent.pointerDown(tag, { ...finger(1), clientX: 450, clientY: 400 })
      fireEvent.pointerUp(tag, { ...finger(1), clientX: 450, clientY: 400 })
      act(() => void vi.advanceTimersByTime(1000))
      expect(viewer.dataset.controls).toBe('shown')
    } finally {
      vi.useRealTimers()
    }

    fireEvent.pointerDown(tag, { ...finger(1), clientX: 400, clientY: 400 })
    fireEvent.pointerDown(stageOf(viewer), { ...finger(2), clientX: 600, clientY: 400 })
    fireEvent.pointerMove(stageOf(viewer), { ...finger(2), clientX: 800, clientY: 400 })
    expect(viewer.querySelector<HTMLElement>('[data-viewer-zoom]')?.style.transform).toMatch(/scale\(2\)$/)
  })
})

describe('adding a person', () => {
  it('puts a frame where the photo is tapped and asks who it is', async () => {
    const { calls, user } = await open([])
    await user.keyboard('p')
    const area = await editor()
    const go = screen.getByRole<HTMLButtonElement>('button', { name: m.face_editor_continue() })
    expect(go.disabled).toBe(true)

    drag(area, [500, 400], [502, 401])
    expect(go.disabled).toBe(false)
    await user.click(go)
    const dialog = await screen.findByRole('dialog', { name: m.person_name_title() })
    await user.type(within(dialog).getByRole('combobox'), 'Carla{Enter}')

    expect(await screen.findByText(m.face_added())).toBeTruthy()
    const [added, named] = sent(calls)
    if (added?.type !== 'addFace' || named?.type !== 'createPerson') throw new Error('other commands')
    expect(added.assetId).toBe('a')
    expect(added.place.left + added.place.width / 2).toBeCloseTo(0.5)
    expect(added.place.top + added.place.height / 2).toBeCloseTo(0.5)
    expect(named).toMatchObject({ faces: { by: 'ids', faceIds: [added.faceId] }, name: 'Carla' })
    await waitFor(() => expect(screen.queryByRole('application')).toBeNull())

    await user.click(screen.getByRole('button', { name: m.action_undo() }))
    await waitFor(() =>
      expect(
        sent(calls)
          .slice(2)
          .map(({ type }) => type),
      ).toEqual(['undoPeopleEdit', 'undoPeopleEdit']),
    )
  })

  it('takes the drawn frame, moved and resized, for somebody known', async () => {
    const { calls, user } = await open([])
    await user.keyboard('i')
    await user.click(await screen.findByRole('button', { name: m.face_add() }))
    const area = await editor()
    // Two tenths across and three down, the photo being 1000 by 667 from 67.
    drag(area, [100, 200], [300, 400])
    const frame = area.querySelector('[data-face-frame]')
    const corner = area.querySelector('[data-corner="bottom-right"]')
    if (!frame || !corner) throw new Error('no frame')
    drag(frame, [200, 300], [300, 300])
    drag(corner, [400, 400], [500, 400])
    await user.click(screen.getByRole('button', { name: m.face_editor_continue() }))
    const dialog = await screen.findByRole('dialog', { name: m.person_name_title() })
    await user.type(within(dialog).getByRole('combobox'), 'Be')
    await user.click(await screen.findByRole('option', { name: /Ben/ }))
    await user.click(within(dialog).getByRole('button', { name: m.ui_save() }))
    await waitFor(() => expect(sent(calls)).toHaveLength(2))
    const [added, given] = sent(calls)
    if (added?.type !== 'addFace') throw new Error('another command')
    expect(added.place.left).toBeCloseTo(0.2)
    expect(added.place.top).toBeCloseTo(0.2)
    expect(added.place.width).toBeCloseTo(0.3)
    expect(added.place.height).toBeCloseTo(0.3)
    expect(given).toMatchObject({ type: 'assignFaces', personId: ben.id })
  })

  it('works with the keyboard alone, and Escape leaves it but not the viewer', async () => {
    const { calls, user, viewer } = await open([])
    await user.keyboard('p')
    const area = await editor()
    await waitFor(() => expect(document.activeElement).toBe(area))
    await user.keyboard('{Enter}')
    const announced = () =>
      within(viewer)
        .getAllByRole('status')
        .map((status) => status.textContent)
    expect(announced()).toContain(m.face_editor_place({ left: 46, top: 42, width: 9, height: 17 }))
    await user.keyboard('{ArrowRight}{ArrowRight}{ArrowDown}{Shift>}{ArrowUp}{/Shift}')
    expect(announced()).toContain(m.face_editor_place({ left: 47, top: 44, width: 9, height: 15 }))
    await user.keyboard('{Enter}')
    expect(await screen.findByRole('dialog', { name: m.person_name_title() })).toBeTruthy()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: m.person_name_title() })).toBeNull())
    act(() => area.focus())

    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('application')).toBeNull())
    expect(document.activeElement).toBe(viewer)
    expect(sent(calls)).toEqual([])
    // Beside the bar for as long as the names show.
    expect(screen.queryByRole('button', { name: m.face_add() })).toBeNull()
    await user.keyboard('n')
    await user.click(screen.getByRole('button', { name: m.face_add() }))
    await editor()
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('application')).toBeNull())
    await user.keyboard('n')
    expect(screen.queryByRole('button', { name: m.face_add() })).toBeNull()
  })

  it('says which picture the frame is in', async () => {
    const { calls, user } = await open([], { edit: edited('a-1') })
    await user.keyboard('p')
    await editor()
    await user.keyboard('{Enter}{Enter}')
    const dialog = await screen.findByRole('dialog', { name: m.person_name_title() })
    await user.type(within(dialog).getByRole('combobox'), 'Carla{Enter}')
    await waitFor(() => expect(sent(calls)).toHaveLength(2))
    expect(sent(calls)[0]).toMatchObject({ type: 'addFace', geometryId: 'a-1' })
  })

  it('takes back what one finger drew once a second one zooms', async () => {
    const { user, viewer } = await open([])
    await user.keyboard('p')
    const area = await editor()
    const finger = (pointerId: number) => ({ pointerType: 'touch', isPrimary: pointerId === 1, pointerId })
    fireEvent.pointerDown(area, { ...finger(1), clientX: 400, clientY: 400 })
    fireEvent.pointerMove(area, { ...finger(1), clientX: 440, clientY: 440 })
    expect(area.querySelector('[data-face-frame]')).not.toBeNull()
    fireEvent.pointerDown(area, { ...finger(2), clientX: 600, clientY: 440 })
    expect(area.querySelector('[data-face-frame]')).toBeNull()
    fireEvent.pointerMove(area, { ...finger(2), clientX: 760, clientY: 440 })
    fireEvent.pointerUp(area, { ...finger(1), clientX: 440, clientY: 440 })
    fireEvent.pointerUp(area, { ...finger(2), clientX: 760, clientY: 440 })
    expect(area.querySelector('[data-face-frame]')).toBeNull()
    expect(viewer.querySelector<HTMLElement>('[data-viewer-zoom]')?.style.transform).toMatch(/scale\(2\)$/)
  })

  it('only names a frame that went through before its name was refused', async () => {
    let refuse = true
    let showAdded: ((faces: AssetFace[]) => void) | undefined
    const answer: typeof applied = (call) => {
      const { command } = commandOf(call)
      // From here on the photo has the frame, as the page asks for it again.
      if (command.type === 'addFace') showAdded?.([face(5, { id: command.faceId, ...command.place, drawn: true })])
      return refuse && command.type !== 'addFace' ? apiError(409, 'command_conflict') : applied(call)
    }
    const { calls, user, show } = await open([], {}, answer)
    await user.keyboard('p')
    await editor()
    await user.keyboard('{Enter}{Enter}')
    const dialog = await screen.findByRole('dialog', { name: m.person_name_title() })
    await user.type(within(dialog).getByRole('combobox'), 'Carla')
    showAdded = show
    await user.keyboard('{Enter}')
    const save = within(dialog).getByRole<HTMLButtonElement>('button', { name: m.ui_save() })
    await waitFor(() => expect(sent(calls)).toHaveLength(2))
    await waitFor(() => expect(save.disabled).toBe(false))
    expect(screen.queryByRole('application', { hidden: true })).not.toBeNull()

    refuse = false
    await user.click(save)
    await waitFor(() => expect(screen.queryByRole('application', { hidden: true })).toBeNull())
    expect(sent(calls).map(({ type }) => type)).toEqual(['addFace', 'createPerson', 'createPerson'])
  })
})

describe('a frame somebody drew', () => {
  it('is moved and removed from its menu, unlike a face the server found', async () => {
    const { calls, user, viewer, show } = await open([
      face(1, { ...place(0.4, 0.4, 0.1, 0.2), person: refTo(anna), drawn: true }),
    ])
    await user.keyboard('n')
    const choose = async (item: string) => {
      await user.click(tags().getByRole('button', { name: 'Anna' }))
      await user.click(await screen.findByRole('menuitem', { name: item }))
    }
    await choose(m.face_frame_move())
    const area = await editor()
    await waitFor(() => expect(document.activeElement).toBe(area))
    await user.keyboard('{ArrowRight}{Enter}')
    expect(await screen.findByText(m.face_frame_moved())).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('application')).toBeNull())
    show([])
    await choose(m.face_frame_remove())
    expect(await screen.findByText(m.face_frame_removed())).toBeTruthy()
    // The tag that had the focus is gone; the keys still work.
    await waitFor(() => expect(screen.queryByRole('toolbar', { name: m.face_tags() })).toBeNull())
    await waitFor(() => expect(document.activeElement).toBe(viewer))
    const [moved, removed] = sent(calls)
    if (moved?.type !== 'moveFace') throw new Error('another command')
    expect(moved.faceId).toBe(faceId(1))
    expect(moved.place.left).toBeCloseTo(0.408)
    expect(moved.place.top).toBeCloseTo(0.4)
    expect(removed).toEqual({ type: 'dismissFace', faceId: faceId(1) })
  })

  it('stays as it is, without a command, when it is saved where it was', async () => {
    const { calls, user } = await open([face(1, { ...place(0.4, 0.4), person: refTo(anna), drawn: true })])
    await user.keyboard('n')
    await user.click(tags().getByRole('button', { name: 'Anna' }))
    await user.click(await screen.findByRole('menuitem', { name: m.face_frame_move() }))
    const area = await editor()
    await waitFor(() => expect(document.activeElement).toBe(area))
    await user.keyboard('{Enter}')
    await waitFor(() => expect(screen.queryByRole('application')).toBeNull())
    expect(sent(calls)).toEqual([])
  })

  it.each([
    ['of a cropped photo', edited('a-1'), edited('a-2', 'a-1')],
    ['of a photo without an edit', undefined, edited('a-1', null)],
    ['back to those of the file', edited('a-1', null), undefined],
  ])('stays where it is put while only light and colour change %s', async (_, from, to) => {
    const drawn = [face(1, { ...place(0.4, 0.4), person: refTo(anna), drawn: true })]
    const { calls, user, show } = await open(drawn, { edit: from }, () => {
      show(drawn, { edit: to })
      return apiError(409, 'place_taken')
    })
    await user.keyboard('n')
    await user.click(tags().getByRole('button', { name: 'Anna' }))
    await user.click(await screen.findByRole('menuitem', { name: m.face_frame_move() }))
    const area = await editor()
    await waitFor(() => expect(document.activeElement).toBe(area))
    const reads = () => calls.filter(({ method, path }) => method === 'GET' && path === '/api/assets/a').length
    const before = reads()
    await user.keyboard('{ArrowRight}{Enter}')
    await waitFor(() => expect(reads()).toBeGreaterThan(before))
    expect(await screen.findByText(m.error_place_taken())).toBeTruthy()
    expect(await editor()).toBe(area)
    expect(area.querySelector<HTMLElement>('[data-face-frame]')?.style.left).not.toBe('400px')
  })

  it('is not moved on a photo that looks different by now, and starts anew on the new picture', async () => {
    const [before, after] = [place(0.4, 0.4), place(0.5, 0.4)]
    const drawn = { person: refTo(anna), drawn: true }
    const { calls, user, show } = await open([face(1, { ...before, ...drawn })], { edit: edited('a-1') }, () => {
      show([face(1, { ...after, ...drawn })], { edit: edited('a-2') })
      return apiError(409, 'picture_changed')
    })
    await user.keyboard('n')
    await user.click(tags().getByRole('button', { name: 'Anna' }))
    await user.click(await screen.findByRole('menuitem', { name: m.face_frame_move() }))
    const area = await editor()
    await waitFor(() => expect(document.activeElement).toBe(area))
    await user.keyboard('{ArrowRight}{Enter}')
    expect(await screen.findByText(m.error_picture_changed())).toBeTruthy()
    expect(sent(calls)).toEqual([expect.objectContaining({ type: 'moveFace', geometryId: 'a-1' })])
    await waitFor(async () =>
      expect((await editor()).querySelector<HTMLElement>('[data-face-frame]')?.style.left).toBe('500px'),
    )
  })
})
