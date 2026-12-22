import { screen, waitFor, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { DuplicateAsset, DuplicateGroup, DuplicatePage } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { apiError, empty, json, mockApi } from '@/test/api'
import { me, renderApp, shellApi } from '@/test/app'
import { personal, shared } from '@/test/timeline'

afterEach(() => {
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
  size: 300_000,
  metadataTags: 40,
  capture: { local: '2024-05-01T12:00:00.000000000', offsetSeconds: 7200, source: 'offset' },
  camera: null,
  exposure: null,
  location: null,
  caption: null,
  favourite: false,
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

async function openDuplicates(groups: DuplicateGroup[], handlers: Parameters<typeof mockApi>[0] = {}) {
  let current = page(groups)
  const calls = mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal, shared]),
    'GET /api/duplicates': () => json(200, current),
    ...handlers,
  })
  const rendered = renderApp('/duplicates')
  const resolve = () => {
    current = page([])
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
      'GET /api/duplicates': () => json(200, page([similar], true)),
    })

    const card = await group(m.duplicates_similar_photo({ count: 2 }))

    expect(keeper(card, heicFacts).getAttribute('aria-checked')).toBe('true')
    expect(keeper(card, jpegFacts).getAttribute('aria-checked')).toBe('false')
    expect(within(card).getByText(m.duplicates_suggested({ reason: m.duplicates_reason_more_pixels() }))).toBeTruthy()
    for (const text of ['Lake', m.duplicates_favourite(), m.duplicates_albums({ count: 2 }), m.duplicates_location()]) {
      expect(within(card).getByText(text)).toBeTruthy()
    }
    expect(within(card).getByText(m.duplicates_trash_note({ days: 30 }))).toBeTruthy()
    expect(screen.getByText(m.duplicates_more())).toBeTruthy()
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
    const loads = () => rendered.calls.filter((call) => call.path === '/api/duplicates').length
    await waitFor(() => expect(loads()).toBe(2), { timeout: 2000 })
  })
})
