import type { Asset, AssetSummary, Library, TimelineAsset, TimelineBucket } from '@/lib/api/schema.gen'

import { me } from './app'

export const personal: Library = {
  id: me.personalLibraryId,
  kind: 'personal',
  name: null,
  members: [{ id: me.id, name: me.name }],
}

/** Another member of the shared library. */
export const ben = { id: '01890a5d-ac96-774b-bcce-b302099a8060', name: 'Ben' }

export const shared: Library = {
  id: '01890a5d-ac96-774b-bcce-b302099a8059',
  kind: 'shared',
  name: 'Family',
  members: [{ id: me.id, name: me.name }, ben],
}

/** A month of `count` assets of about square shape, without places. */
export function bucket(month: string, count: number, extra: Partial<TimelineBucket> = {}): TimelineBucket {
  return { month, count, aspects: 'g'.repeat(count), places: [], morePlaces: 0, ...extra }
}

/** A timeline entry taken on `day` of `month` (`YYYY-MM`) at noon. */
export function entry(id: string, month: string, day = 1, extra: Partial<TimelineAsset> = {}): TimelineAsset {
  return {
    id,
    libraryId: personal.id,
    contributorId: me.id,
    kind: 'image',
    aspectRatio: 1.5,
    thumbhash: null,
    capture: {
      local: `${month}-${String(day).padStart(2, '0')}T12:00:00.000000000`,
      offsetSeconds: 7200,
      source: 'offset',
    },
    durationMs: null,
    favourite: false,
    livePhoto: false,
    raw: false,
    stack: null,
    ...extra,
  }
}

/** The asset behind a timeline entry, with one photo resource. */
export function detail(timeline: TimelineAsset, extra: Partial<Asset> = {}): Asset {
  return {
    id: timeline.id,
    libraryId: timeline.libraryId,
    contributor: timeline.contributorId === ben.id ? ben : { id: me.id, name: me.name },
    kind: timeline.kind,
    capture: timeline.capture,
    camera: null,
    location: null,
    width: 3000,
    height: 2000,
    thumbhash: timeline.thumbhash,
    durationMs: timeline.durationMs,
    livePhoto: timeline.livePhoto,
    cameraPhoto: true,
    favourite: timeline.favourite,
    rating: null,
    keywords: [],
    archived: false,
    caption: null,
    trashedAt: null,
    display: 'processed',
    primaryResourceId: `${timeline.id}-r`,
    guestName: null,
    traits: {},
    stackId: null,
    createdAt: '2026-01-01T00:00:00Z',
    resources: [
      {
        id: `${timeline.id}-r`,
        role: 'photo',
        sha256: 'a'.repeat(64),
        size: 3_245_000,
        originalFilename: `${timeline.id}.jpg`,
        mimeType: 'image/jpeg',
        width: 3000,
        height: 2000,
        durationMs: null,
        cameraRaw: false,
        createdAt: '2026-01-01T00:00:00Z',
      },
    ],
    keys: [],
    faces: [],
    ...extra,
  }
}

/** Gives elements a width, which the timeline lays its rows out in; happy-dom has no layout. */
export function withLayoutWidth(width: number): () => void {
  const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientWidth')
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => width })
  return () => {
    if (original) Object.defineProperty(HTMLElement.prototype, 'clientWidth', original)
  }
}

/** The asset behind a timeline entry as lists such as albums and the trash carry it. */
export function summary(timeline: TimelineAsset, extra: Partial<AssetSummary> = {}): AssetSummary {
  const asset = detail(timeline)
  return {
    id: asset.id,
    libraryId: asset.libraryId,
    contributorId: timeline.contributorId,
    kind: asset.kind,
    capture: asset.capture,
    width: asset.width,
    height: asset.height,
    durationMs: asset.durationMs,
    livePhoto: asset.livePhoto,
    cameraPhoto: asset.cameraPhoto,
    favourite: asset.favourite,
    rating: asset.rating,
    keywords: asset.keywords,
    archived: asset.archived,
    caption: asset.caption,
    trashedAt: asset.trashedAt,
    trashedBy: null,
    display: asset.display,
    primaryResourceId: asset.primaryResourceId,
    stackId: asset.stackId,
    createdAt: asset.createdAt,
    resources: asset.resources,
    thumbhash: timeline.thumbhash,
    ...extra,
  }
}
