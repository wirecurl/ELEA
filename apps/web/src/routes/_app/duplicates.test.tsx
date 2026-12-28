import { act, screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { DuplicateAsset, DuplicateGroup, DuplicatePage } from '@/lib/api/schema.gen'
import { facts } from '@/lib/duplicates/facts'
import { m } from '@/paraglide/messages'
import { apiError, applied, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { withResizeObserver, withWindowLayout } from '@/test/layout'
import { personal, shared } from '@/test/timeline'

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const asset = (id: string, change: Partial<DuplicateAsset> = {}): DuplicateAsset => ({
  id: `01890a5d-ac96-774b-bcce-b3020990000${id}`,
  libraryId: personal.id,
  contributor: { id: me.id, name: me.name },
  createdAt: '2024-05-02T08:00:00Z',
  kind: 'image',
  filename: `IMG_000${id}.JPG`,
  width: 1600,
  height: 1200,
  durationMs: null,
  mimeType: 'image/jpeg',
  codec: null,
  raw: false,
  edited: false,
  size: 300_000,
  metadataTags: 40,
  capture: { local: '2024-05-01T12:00:00.000000000', offsetSeconds: 7200, source: 'offset' },
  camera: null,
  exposure: null,
  location: null,
  place: null,
  caption: null,
  favourite: false,
  rating: null,
  keywords: [],
  albumCount: 0,
  livePhoto: false,
  stackId: null,
  shown: { resourceId: `01890a5d-ac96-774b-bcce-b3020990100${id}`, mimeType: 'image/jpeg', width: 1600, height: 1200 },
  thumbhash: null,
  ...change,
})

const heic = asset('1', { width: 4032, height: 3024, mimeType: 'image/heic', size: 2_000_000 })
const jpeg = asset('2', {
  caption: 'Lake',
  favourite: true,
  albumCount: 2,
  location: { latitude: 47.5, longitude: 7.5 },
})
const similar: DuplicateGroup = {
  id: '01890a5d-ac96-774b-bcce-b30209900101',
  kind: 'similar',
  assets: [heic, jpeg],
  keepReason: 'morePixels',
  captionChoices: [],
  captureChoices: [],
}
const page = (groups: DuplicateGroup[], hasMore = false): DuplicatePage => ({ groups, hasMore, trashDays: 30 })

async function openDuplicates(
  groups: DuplicateGroup[],
  handlers: Parameters<typeof mockApi>[0] = {},
  path = '/duplicates',
) {
  let current = page(groups)
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/duplicates?offset=0&limit=50': () => json(200, current),
    ...handlers,
  })
  const rendered = renderApp(path)
  const resolve = (left: DuplicateGroup[] = []) => {
    current = page(left)
  }
  return { calls, resolve, ...rendered }
}

const group = (title: string) => screen.findByRole('region', { name: title })
const keeper = (scope: HTMLElement, description: string) =>
  within(scope).getByRole('radio', { name: m.duplicates_keep_asset({ description }) })
const heicFacts = `${m.info_pixels({ width: 4032, height: 3024 })} · HEIC · 2 MB`
const jpegFacts = `${m.info_pixels({ width: 1600, height: 1200 })} · JPEG · 300 kB`
const commands = (calls: { method: string; path: string; body: unknown }[]) =>
  calls.filter((call) => call.path === '/api/commands').map((call) => Object(call.body).command)

describe('duplicates', () => {
  it('says when there is nothing to review', async () => {
    await openDuplicates([])

    expect(await screen.findByText(m.duplicates_empty_title())).toBeTruthy()
  })

  it('shows the assets side by side with the suggested one chosen and why', async () => {
    await openDuplicates([similar], {
      'GET /api/duplicates?offset=0&limit=50': () => json(200, page([similar], true)),
    })

    const card = await group(m.duplicates_similar_photo({ count: 2 }))

    expect(keeper(card, heicFacts).getAttribute('aria-checked')).toBe('true')
    expect(keeper(card, jpegFacts).getAttribute('aria-checked')).toBe('false')
    expect(within(card).getByText(m.duplicates_suggested({ reason: m.duplicates_reason_more_pixels() }))).toBeTruthy()
    for (const text of ['Lake', m.duplicates_favourite(), m.duplicates_albums({ count: 2 }), m.duplicates_location()]) {
      expect(within(card).getByText(text)).toBeTruthy()
    }
    expect(within(card).getByText(m.duplicates_trash_note({ days: 30 }))).toBeTruthy()
    expect(screen.getByRole('button', { name: m.duplicates_more() })).toBeTruthy()
  })

  it('compares photos without their edits, and says which are edited', async () => {
    await openDuplicates([{ ...similar, assets: [heic, { ...jpeg, edited: true }] }])

    const card = await group(m.duplicates_similar_photo({ count: 2 }))

    expect(within(card).getAllByText(m.duplicates_edited())).toHaveLength(1)
    await waitFor(() =>
      expect([...card.querySelectorAll('img')].map((image) => image.getAttribute('src'))).toEqual([
        `/api/assets/${heic.id}/thumbnail?unedited=true`,
        `/api/assets/${jpeg.id}/thumbnail?unedited=true`,
      ]),
    )
  })

  it('is kept, merged and compared from its context menu', async () => {
    const { user, calls } = await openDuplicates([{ ...similar, captionChoices: [heic.id, jpeg.id] }], {
      'POST /api/commands': applied,
    })
    const card = await group(m.duplicates_similar_photo({ count: 2 }))
    const items = async () => (await screen.findAllByRole('menuitem')).map((item) => item.textContent)

    await user.pointer({ keys: '[MouseRight]', target: keeper(card, jpegFacts) })
    expect(await items()).toEqual([
      m.duplicates_compare(),
      m.duplicates_keep_this(),
      `${m.duplicates_merge()}${m.duplicates_choose_caption()}`,
      m.duplicates_dismiss(),
    ])
    await user.click(screen.getByRole('menuitem', { name: m.duplicates_keep_this() }))
    await waitFor(() => expect(keeper(card, jpegFacts).getAttribute('aria-checked')).toBe('true'))

    // The one that stays needs no such entry, and neither does the card around the two.
    await user.pointer({ keys: '[MouseRight]', target: keeper(card, jpegFacts) })
    expect(await items()).not.toContain(m.duplicates_keep_this())
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await user.pointer({ keys: '[MouseRight]', target: card })
    expect(await items()).not.toContain(m.duplicates_keep_this())
    expect(commands(calls)).toEqual([])
    await user.click(screen.getByRole('menuitem', { name: m.duplicates_compare() }))
    expect(await screen.findByRole('dialog', { name: m.duplicates_similar_photo({ count: 2 }) })).toBeTruthy()
  })

  it('merges into the asset the user chose and shows what is left', async () => {
    const rendered = await openDuplicates([similar], {
      'POST /api/commands': () => {
        rendered.resolve()
        return json(200, { id: 'x', appliedAt: '2026-12-22T10:00:00Z' })
      },
    })
    const card = await group(m.duplicates_similar_photo({ count: 2 }))

    await rendered.user.click(keeper(card, jpegFacts))
    await rendered.user.click(within(card).getByRole('button', { name: m.duplicates_merge() }))

    expect(await screen.findByText(m.duplicates_merged())).toBeTruthy()
    expect(commands(rendered.calls)).toEqual([
      { type: 'mergeDuplicates', groupId: similar.id, assetIds: [heic.id, jpeg.id], keepAssetId: jpeg.id },
    ])
    const id = rendered.calls.find((call) => call.path === '/api/commands')?.body
    expect(Object(id).id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7/)
    expect(await screen.findByText(m.duplicates_empty_title())).toBeTruthy()
  })

  it('merges only once the differing caption and capture time are chosen', async () => {
    const other = asset('3', { caption: 'Sea', capture: { local: '2024-05-02T08:30:00.000000000', source: 'local' } })
    const conflicting = {
      ...similar,
      assets: [heic, jpeg, other],
      captionChoices: [jpeg.id, other.id],
      captureChoices: [heic.id, other.id],
    }
    const rendered = await openDuplicates([conflicting], {
      'POST /api/commands': () => json(200, { id: 'x', appliedAt: '2026-12-22T10:00:00Z' }),
    })
    const card = await group(m.duplicates_similar_photo({ count: 3 }))
    const merge = within(card).getByRole('button', { name: m.duplicates_merge() })

    expect(merge.hasAttribute('disabled')).toBe(true)
    expect(within(card).getByText(m.duplicates_choose())).toBeTruthy()
    const captions = within(card).getByRole('group', { name: m.duplicates_caption_legend() })
    await rendered.user.click(within(captions).getByRole('radio', { name: 'Sea' }))
    expect(merge.hasAttribute('disabled')).toBe(true)
    expect(within(card).getByText(m.duplicates_choose_capture())).toBeTruthy()
    const times = within(card).getByRole('group', { name: m.duplicates_capture_legend() })
    await rendered.user.click(within(times).getAllByRole('radio')[1] as HTMLElement)
    await waitFor(() => expect(merge.hasAttribute('disabled')).toBe(false))
    await rendered.user.click(merge)

    await waitFor(() =>
      expect(commands(rendered.calls)).toEqual([
        {
          type: 'mergeDuplicates',
          groupId: similar.id,
          assetIds: [heic.id, jpeg.id, other.id],
          keepAssetId: heic.id,
          captionFrom: other.id,
          captureFrom: other.id,
        },
      ]),
    )
  })

  it('keeps the shared asset of a personal copy', async () => {
    const copy: DuplicateGroup = {
      ...similar,
      kind: 'personalCopy',
      assets: [asset('4', { libraryId: shared.id }), asset('5')],
      keepReason: 'sharedLibrary',
    }
    await openDuplicates([copy])

    const card = await group(m.duplicates_personal_copy_title())

    const [kept, personalCopy] = within(card).getAllByRole('radio')
    expect(kept?.getAttribute('aria-checked')).toBe('true')
    expect(personalCopy?.hasAttribute('data-disabled')).toBe(true)
    expect(await within(card).findByText(shared.name ?? '')).toBeTruthy()
    expect(within(card).getByText(m.library_personal())).toBeTruthy()
  })

  it('chooses the keeper with the arrow keys', async () => {
    const rendered = await openDuplicates([similar])
    const card = await group(m.duplicates_similar_photo({ count: 2 }))

    keeper(card, heicFacts).focus()
    await rendered.user.keyboard('{ArrowRight}')

    await waitFor(() => expect(keeper(card, jpegFacts).getAttribute('aria-checked')).toBe('true'))
  })

  it('dismisses a group that is not duplicates', async () => {
    const rendered = await openDuplicates([similar], {
      [`POST /api/duplicates/${similar.id}/dismiss`]: () => {
        rendered.resolve()
        return empty()
      },
    })
    const card = await group(m.duplicates_similar_photo({ count: 2 }))

    await rendered.user.click(within(card).getByRole('button', { name: m.duplicates_dismiss() }))

    expect(await screen.findByText(m.duplicates_dismissed())).toBeTruthy()
    expect(await screen.findByText(m.duplicates_empty_title())).toBeTruthy()
    expect(commands(rendered.calls)).toEqual([])
  })

  it('says when the group changed since it was shown', async () => {
    const rendered = await openDuplicates([similar], {
      'POST /api/commands': () => apiError(409, 'duplicates_changed'),
    })
    const card = await group(m.duplicates_similar_photo({ count: 2 }))

    await rendered.user.click(within(card).getByRole('button', { name: m.duplicates_merge() }))

    expect(await screen.findByText(m.error_duplicates_changed())).toBeTruthy()
    const loads = () => rendered.calls.filter((call) => call.path.startsWith('/api/duplicates?')).length
    await waitFor(() => expect(loads()).toBe(2))
  })

  it('falls back to the suggestion when the chosen asset left the group', async () => {
    const other = asset('3', { size: 500_000 })
    const rendered = await openDuplicates([{ ...similar, assets: [heic, jpeg, other] }], {
      'POST /api/commands': () => apiError(409, 'duplicates_changed'),
    })
    const card = await group(m.duplicates_similar_photo({ count: 3 }))
    await rendered.user.click(keeper(card, jpegFacts))
    rendered.resolve([{ ...similar, assets: [heic, other] }])

    await rendered.user.click(within(card).getByRole('button', { name: m.duplicates_merge() }))

    const changed = await group(m.duplicates_similar_photo({ count: 2 }))
    await waitFor(() => expect(keeper(changed, heicFacts).getAttribute('aria-checked')).toBe('true'))
  })
})

describe('comparison', () => {
  const second: DuplicateGroup = {
    ...similar,
    id: '01890a5d-ac96-774b-bcce-b30209900102',
    assets: [asset('6', { size: 400_000 }), asset('7')],
    keepReason: 'largerFile',
  }
  const title = m.duplicates_similar_photo({ count: 2 })
  const pane = (number: number, format: string, ...states: string[]) =>
    [m.duplicates_asset_number({ number }), format, ...states].join(', ')
  const differing = (label: string) => new RegExp(`^${label}\\s*, ${m.duplicates_facts_differs()}$`)
  const open = async (rendered: Awaited<ReturnType<typeof openDuplicates>>, index = 0) => {
    const [card] = (await screen.findAllByRole('region', { name: title })).slice(index)
    await rendered.user.click(within(card as HTMLElement).getByRole('button', { name: m.duplicates_compare() }))
    return screen.findByRole('dialog', { name: title })
  }

  it('has the menu of the photo compared under the menu key, and goes on with its keys after', async () => {
    const rendered = await openDuplicates([similar])
    const dialog = await open(rendered)

    await rendered.user.keyboard('{ContextMenu}')
    expect((await screen.findAllByRole('menuitem')).map((item) => item.textContent)).toEqual([
      `${m.duplicates_keep_this()}2`,
      `${m.duplicates_merge()}M`,
      `${m.duplicates_dismiss()}D`,
    ])
    await rendered.user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull())
    await waitFor(() => expect(document.activeElement).toBe(dialog))
    await rendered.user.keyboard('2')
    expect(within(dialog).getByRole('region', { name: pane(2, 'JPEG', m.duplicates_keeping()) })).toBeTruthy()
  })

  it('zooms close up and back with Z, and fits with 0', async () => {
    withWindowLayout()
    const resize = withResizeObserver()
    const rendered = await openDuplicates([similar])
    const dialog = await open(rendered)
    act(resize)
    const scale = () => within(dialog).getByRole('button', { name: m.zoom_reset() }).textContent
    expect(scale()).toBe(m.zoom_fit())
    for (const back of ['z', '0']) {
      await rendered.user.keyboard('z')
      expect(scale()).toMatch(/%$/)
      await rendered.user.keyboard(back)
      expect(scale()).toBe(m.zoom_fit())
    }
  })

  it('takes its keys again after its list of shortcuts', async () => {
    const rendered = await openDuplicates([similar])
    const dialog = await open(rendered)

    await rendered.user.keyboard('?')
    const help = await screen.findByRole('dialog', { name: m.shortcuts_title() })
    await waitFor(() => expect(help.contains(document.activeElement)).toBe(true))
    await rendered.user.keyboard('{Escape}')

    await waitFor(() => expect(document.activeElement).toBe(dialog))
  })

  it('lines up the fields that differ and marks the one the suggestion rests on', async () => {
    const rendered = await openDuplicates([similar])
    const dialog = await open(rendered)

    expect(
      within(dialog).getByRole('region', {
        name: pane(1, 'HEIC', m.duplicates_keeping(), m.duplicates_suggested_short()),
      }),
    ).toBeTruthy()
    expect(within(dialog).getByRole('region', { name: pane(2, 'JPEG') })).toBeTruthy()
    const format = within(dialog).getByRole('rowheader', {
      name: differing(m.duplicates_fact_format()),
    }).parentElement
    expect(format?.textContent).toContain('HEIC')
    expect(format?.textContent).toContain('JPEG')
    const dimensions = within(dialog).getByRole('rowheader', {
      name: differing(m.duplicates_fact_dimensions()),
    }).parentElement
    expect(dimensions?.textContent).toContain(m.duplicates_preferred({ reason: m.duplicates_reason_more_pixels() }))
    expect(within(dialog).queryByRole('rowheader', { name: m.duplicates_fact_library() })).toBeNull()

    const same = facts([heic, jpeg], 'morePixels', { libraryName: () => m.library_personal() }).filter(
      (fact) => !fact.differs && !fact.deciding,
    ).length
    await rendered.user.click(
      within(dialog).getByRole('button', { name: m.duplicates_facts_show_same({ count: same }) }),
    )
    expect(within(dialog).getByRole('rowheader', { name: m.duplicates_fact_library() })).toBeTruthy()
  })

  it('names the place a photo was taken with its coordinates beneath', async () => {
    const place = {
      id: 2_661_604,
      city: 'Basel',
      region: 'Basel-City',
      countryCode: 'CH',
      latitude: 47.56,
      longitude: 7.57,
    }
    const rendered = await openDuplicates([{ ...similar, assets: [heic, { ...jpeg, place }] }])
    const dialog = await open(rendered)

    const location = within(dialog).getByRole('rowheader', {
      name: differing(m.duplicates_fact_location()),
    }).parentElement
    expect(location?.textContent).toContain('Basel, Basel-City, Switzerland')
    expect(location?.textContent).toContain('47.5°, 7.5°')
  })

  it('offers a splitter and a toggle for the fields', async () => {
    const rendered = await openDuplicates([similar])
    const dialog = await open(rendered)

    const toggle = within(dialog).getByRole('button', { name: m.duplicates_facts_toggle() })
    expect(toggle.getAttribute('aria-pressed')).toBe('true')
    expect(toggle.getAttribute('aria-keyshortcuts')).toBe('I')
    expect(within(dialog).getByRole('separator', { name: m.duplicates_facts_resize() })).toBeTruthy()
  })

  it('keeps the buttons it cannot use in sight, only disabled', async () => {
    const rendered = await openDuplicates([similar])
    const dialog = await open(rendered)

    for (const name of [m.zoom_out(), m.duplicates_previous_group(), m.duplicates_next_group()]) {
      const button = within(dialog).getByRole('button', { name })
      expect(button.hasAttribute('disabled')).toBe(true)
      expect(button.className).not.toMatch(/disabled:opacity-0/)
    }
  })

  it('opens the group the address names and closes back to the list', async () => {
    const rendered = await openDuplicates([similar], {}, `/duplicates?group=${similar.id}`)

    const dialog = await screen.findByRole('dialog', { name: title })
    expect(within(dialog).getByText(m.duplicates_position({ index: 1, count: 1 }))).toBeTruthy()
    await rendered.user.keyboard('{Escape}')

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(rendered.router.state.location.search).toEqual({})
  })

  it('closes when the address names a group that is not in the list', async () => {
    const rendered = await openDuplicates([similar], {}, '/duplicates?group=01890a5d-ac96-774b-bcce-b302099009ff')

    expect(await group(title)).toBeTruthy()
    await waitFor(() => expect(rendered.router.state.location.search).toEqual({}))
    expect(screen.queryByRole('dialog')).toBeNull()
  })

  it('keeps, flips and steps to the next group with the keyboard', async () => {
    const rendered = await openDuplicates([similar, second])
    const dialog = await open(rendered)

    await rendered.user.keyboard('2')
    expect(within(dialog).getByRole('region', { name: pane(2, 'JPEG', m.duplicates_keeping()) })).toBeTruthy()
    expect(within(dialog).getByRole('region', { name: pane(1, 'HEIC', m.duplicates_suggested_short()) })).toBeTruthy()

    await rendered.user.keyboard('f')
    const flipped = () =>
      within(dialog)
        .getAllByRole('region', { hidden: true })
        .filter((section) => section.matches('section'))
        .map((section) => section.hasAttribute('inert'))
    expect(flipped()).toEqual([false, true])
    await rendered.user.keyboard(' ')
    expect(flipped()).toEqual([true, false])
    await rendered.user.keyboard('f')
    expect(flipped()).toEqual([false, false])

    await rendered.user.keyboard('{ArrowRight}')
    const next = await screen.findByRole('dialog', { name: title })
    expect(await within(next).findByText(m.duplicates_position({ index: 2, count: 2 }))).toBeTruthy()
    expect(rendered.router.state.location.search).toEqual({ group: second.id })
    await rendered.user.keyboard('{ArrowRight}')
    expect(rendered.router.state.location.search).toEqual({ group: second.id })
  })

  it('loads the next page when stepping past the last loaded group', async () => {
    const rendered = await openDuplicates([], {
      'GET /api/duplicates?offset=0&limit=50': () => json(200, page([similar], true)),
      'GET /api/duplicates?offset=1&limit=50': () => json(200, page([second])),
    })
    const dialog = await open(rendered)
    expect(within(dialog).getByText(m.duplicates_position_more({ index: 1, count: 1 }))).toBeTruthy()

    await rendered.user.keyboard('{ArrowRight}')

    await waitFor(() => expect(rendered.router.state.location.search).toEqual({ group: second.id }))
    const next = await screen.findByRole('dialog', { name: title })
    expect(await within(next).findByText(m.duplicates_position({ index: 2, count: 2 }))).toBeTruthy()
    expect(screen.queryByRole('button', { name: m.duplicates_more() })).toBeNull()
  })

  it('stays on the group when the next page fails to load', async () => {
    const rendered = await openDuplicates([], {
      'GET /api/duplicates?offset=0&limit=50': () => json(200, page([similar], true)),
      'GET /api/duplicates?offset=1&limit=50': () => apiError(500, 'internal'),
    })
    const dialog = await open(rendered)

    await rendered.user.keyboard('{ArrowRight}')

    expect(await screen.findByText(m.error_internal())).toBeTruthy()
    expect(rendered.router.state.location.search).toEqual({ group: similar.id })
    expect(within(dialog).getByText(m.duplicates_position_more({ index: 1, count: 1 }))).toBeTruthy()
  })

  it('opens the group that moved up after deciding the last loaded one', async () => {
    let current = page([similar], true)
    const rendered = await openDuplicates([], {
      'GET /api/duplicates?offset=0&limit=50': () => json(200, current),
      'POST /api/commands': () => {
        current = page([second])
        return json(200, { id: 'x', appliedAt: '2026-12-22T10:00:00Z' })
      },
    })
    await open(rendered)

    await rendered.user.keyboard('m')

    await waitFor(() => expect(rendered.router.state.location.search).toEqual({ group: second.id }))
    const next = await screen.findByRole('dialog', { name: title })
    expect(await within(next).findByText(m.duplicates_position({ index: 1, count: 1 }))).toBeTruthy()
  })

  it('loads more groups into the list on request', async () => {
    const rendered = await openDuplicates([], {
      'GET /api/duplicates?offset=0&limit=50': () => json(200, page([similar], true)),
      'GET /api/duplicates?offset=1&limit=50': () => json(200, page([similar, second])),
    })
    await group(title)

    await rendered.user.click(screen.getByRole('button', { name: m.duplicates_more() }))

    await waitFor(() => expect(screen.getAllByRole('region', { name: title })).toHaveLength(2))
    expect(screen.queryByRole('button', { name: m.duplicates_more() })).toBeNull()
  })

  it('merges with M, tells how long the others stay in the trash and opens the next group', async () => {
    const rendered = await openDuplicates([similar, second], {
      'POST /api/commands': () => {
        rendered.resolve([second])
        return json(200, { id: 'x', appliedAt: '2026-12-22T10:00:00Z' })
      },
    })
    await open(rendered)

    await rendered.user.keyboard('m')

    expect(await screen.findByText(m.duplicates_merged())).toBeTruthy()
    expect(screen.getByText(m.duplicates_merged_note({ days: 30 }))).toBeTruthy()
    expect(commands(rendered.calls)).toEqual([
      { type: 'mergeDuplicates', groupId: similar.id, assetIds: [heic.id, jpeg.id], keepAssetId: heic.id },
    ])
    await waitFor(() => expect(rendered.router.state.location.search).toEqual({ group: second.id }))
    const next = await screen.findByRole('dialog', { name: title })
    expect(await within(next).findByText(m.duplicates_position({ index: 1, count: 1 }))).toBeTruthy()
  })

  it('carries the choice from the list into the comparison and back', async () => {
    const other = asset('3', { caption: 'Sea', size: 500_000 })
    const conflicting = { ...similar, assets: [heic, jpeg, other], captionChoices: [jpeg.id, other.id] }
    const name = m.duplicates_similar_photo({ count: 3 })
    const rendered = await openDuplicates([conflicting])
    const card = await group(name)
    const caption = (scope: HTMLElement) =>
      within(within(scope).getByRole('group', { name: m.duplicates_caption_legend() })).getByRole('radio', {
        name: 'Sea',
      })
    await rendered.user.click(keeper(card, jpegFacts))
    await rendered.user.click(caption(card))

    await rendered.user.click(within(card).getByRole('button', { name: m.duplicates_compare() }))
    const dialog = await screen.findByRole('dialog', { name })
    expect(within(dialog).getByRole('region', { name: pane(2, 'JPEG', m.duplicates_keeping()) })).toBeTruthy()
    expect(within(dialog).getByRole('combobox', { name: m.duplicates_caption_legend() }).textContent).toContain('Sea')

    await rendered.user.keyboard('1')
    await rendered.user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())

    expect(keeper(card, heicFacts).getAttribute('aria-checked')).toBe('true')
    expect(caption(card).getAttribute('aria-checked')).toBe('true')
  })

  it('does not merge with M before the differing caption is chosen', async () => {
    const other = asset('3', { caption: 'Sea' })
    const conflicting = { ...similar, assets: [heic, jpeg, other], captionChoices: [jpeg.id, other.id] }
    const rendered = await openDuplicates([conflicting])
    const card = await group(m.duplicates_similar_photo({ count: 3 }))
    await rendered.user.click(within(card).getByRole('button', { name: m.duplicates_compare() }))
    const dialog = await screen.findByRole('dialog', { name: m.duplicates_similar_photo({ count: 3 }) })

    await rendered.user.keyboard('m')

    expect(within(dialog).getByRole('button', { name: m.duplicates_merge() }).hasAttribute('disabled')).toBe(true)
    expect(await screen.findAllByText(m.duplicates_choose_caption())).not.toHaveLength(0)
    expect(commands(rendered.calls)).toEqual([])
  })

  it('dismisses with D and closes after the last group', async () => {
    const rendered = await openDuplicates([similar], {
      [`POST /api/duplicates/${similar.id}/dismiss`]: () => {
        rendered.resolve()
        return empty()
      },
    })
    await open(rendered)

    await rendered.user.keyboard('d')

    expect(await screen.findByText(m.duplicates_dismissed())).toBeTruthy()
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull())
    expect(await screen.findByText(m.duplicates_empty_title())).toBeTruthy()
  })
})
