import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { Asset, AssetFace } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { type ApiCall, applied, commandsIn, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { withResizeObserver, withWindowLayout } from '@/test/layout'
import { face, faceId, person } from '@/test/people'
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
const place = (left: number, top: number, width = 0.1, height = 0.15) => ({ left, top, width, height })

/** Opens photo a, which fits 1000 by 667 in the 1000 by 800 stage, 67 from the top. */
async function open(faces: AssetFace[], extra: Partial<Asset> = {}, answer = applied) {
  const [photo, other] = [entry('a', '2024-06', 20), entry('b', '2024-06', 10)]
  let shown = detail(photo, { faces, ...extra })
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 2)]),
    'GET /api/timeline?scope=all&month=2024-06': () => json(200, [photo, other]),
    'GET /api/assets/a': () => json(200, shown),
    'GET /api/assets/b': () => json(200, detail(other, { faces: [face(9, { person: refTo(ben) })] })),
    'GET /api/people?scope=all': () => json(200, { enabled: false, people: [anna, ben], suggestionCount: 0 }),
    'GET /api/assets/a/video': () => new Response('x', { status: 206 }),
    'POST /api/commands': answer,
  })
  const { user, router } = renderApp('/photos/a')
  const viewer = await screen.findByRole('dialog')
  await within(viewer).findByRole('link', { name: m.viewer_download() })
  return {
    calls,
    user,
    router,
    viewer,
    show: (next: AssetFace[]) => {
      shown = detail(photo, { faces: next, ...extra })
    },
  }
}

const stageOf = (viewer: HTMLElement) => viewer.querySelector<HTMLElement>('[data-viewer-stage]') ?? viewer
const tags = () => within(screen.getByRole('toolbar', { name: m.face_tags() }))
const sent = (calls: ApiCall[]) => commandsIn(calls)

describe('names on a photo', () => {
  it('come and go with n and the button, and stay for the next photos', async () => {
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
    expect(screen.getByRole('button', { name: m.viewer_names() }).getAttribute('aria-pressed')).toBe('true')

    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(router.state.location.pathname).toBe('/photos/b'))
    expect(await screen.findByRole('button', { name: 'Ben' })).toBeTruthy()

    await user.click(screen.getByRole('button', { name: m.viewer_names() }))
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
    await user.keyboard('0')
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
    await user.click(await screen.findByRole('button', { name: m.action_undo() }))
    await waitFor(() => expect(sent(calls)).toHaveLength(3))
    expect(sent(calls)).toEqual([
      { type: 'dismissFace', faceId: faceId(1) },
      { type: 'assignFaces', personId: ben.id, faces: { by: 'ids', faceIds: [faceId(2)] } },
      { type: 'undoPeopleEdit', commandId: expect.any(String) },
    ])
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

  it('show at the face under the mouse while they are off, but not without a name', async () => {
    const { viewer } = await open([face(1, { ...place(0.1, 0.3), person: refTo(anna) }), face(2, place(0.5, 0.3))])
    const hints = [...viewer.querySelectorAll('[data-face-hint]')]
    expect(hints.map((hint) => hint.textContent)).toEqual(['Anna', ''])
    expect(hints.every((hint) => hint.getAttribute('aria-hidden') === 'true')).toBe(true)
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
    await waitFor(() => expect(screen.queryByRole('toolbar', { name: m.face_tags() })).toBeNull())
    fireEvent.ended(motion)
    expect(tags().getByRole('button', { name: 'Anna' })).toBeTruthy()
  })

  it('are not there on a video', async () => {
    const { user } = await open([], { kind: 'video' })
    // The timeline still lists it as a photo until the asset is there.
    await user.keyboard('n')
    expect(screen.queryByRole('button', { name: m.viewer_names() })).toBeNull()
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
