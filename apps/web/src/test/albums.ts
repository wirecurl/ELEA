import type { Album, AlbumItem, AssetSummary, PublicAsset } from '@/lib/api/schema.gen'

import { me } from './app'

const anna = { id: me.id, name: me.name }

/** An album of the signed-in user's, shared with nobody, unless `fields` say otherwise. */
export const albumOf = (fields: Pick<Album, 'id' | 'name'> & Partial<Album>): Album => ({
  assetCount: 0,
  counted: true,
  coverAssetId: null,
  coverInLibrary: true,
  createdAt: '2026-01-01T00:00:00Z',
  owner: anna,
  role: 'owner',
  memberCount: 0,
  smart: false,
  criteriaGone: false,
  newestLocal: null,
  coverChosen: false,
  ...fields,
})

/** An entry of an album that is in the user's library too, which they may take out. */
export const ownItem = (asset: AssetSummary, fields: Partial<AlbumItem> = {}): AlbumItem => ({
  asset: { source: 'library', ...asset },
  addedBy: anna,
  canRemove: true,
  ...fields,
})

/** An entry the user sees through the album alone. */
export const sharedItem = (
  id: string,
  addedBy: AlbumItem['addedBy'],
  {
    canDownload = false,
    canRemove = false,
    ...picture
  }: Partial<PublicAsset> & Partial<Record<'canDownload' | 'canRemove', boolean>> = {},
): AlbumItem => ({
  asset: {
    source: 'album',
    canDownload,
    picture: {
      id,
      kind: 'image',
      capturedLocal: '2024-06-10T12:00:00.000000000',
      width: 3000,
      height: 2000,
      durationMs: null,
      livePhoto: false,
      thumbhash: null,
      ...picture,
    },
  },
  addedBy,
  canRemove,
})
