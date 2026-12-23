import { albumMediaUrls, previewUrl, thumbnailUrl, videoUrl } from '@/lib/api/endpoints'
import type { Album, AlbumItem, AssetSummary, PublicAsset } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** Whether the user may add to an album; a smart one fills itself. */
export const canAddTo = (album: Pick<Album, 'role' | 'smart'>) => album.role !== 'viewer' && !album.smart

/** Where the thumbnail of an album's cover comes from, when it has one. */
export function coverUrl({ id, coverAssetId, coverThumbhash, coverInLibrary }: Album): string | undefined {
  if (!coverAssetId) return undefined
  const thumbnail = coverInLibrary ? thumbnailUrl : albumMediaUrls(id).thumbnail
  return thumbnail(coverAssetId, coverThumbhash)
}

/** Who shares an album with the user, or with how many people they share it; nothing for one of theirs alone. */
export function sharedLine({ role, owner, memberCount }: Album): string | undefined {
  if (role !== 'owner') return m.album_shared_by({ name: owner.name })
  if (memberCount === 0) return undefined
  return m.album_shared_with({ count: memberCount, shown: formatCount(memberCount) })
}

/** The asset of an album's entry: as in the user's library, or the little an album tells of somebody else's. */
export const pictureOf = ({ asset }: AlbumItem): AssetSummary | PublicAsset =>
  asset.source === 'library' ? asset : asset.picture

/** Where an album's images and videos come from: the album itself for those the user sees through it alone. */
export function itemMediaUrls(album: string, items: readonly AlbumItem[]) {
  const foreign = new Set(items.filter(({ asset }) => asset.source === 'album').map((item) => pictureOf(item).id))
  const library = { thumbnail: thumbnailUrl, preview: previewUrl, video: videoUrl }
  const shared = albumMediaUrls(album)
  const of = (id: string) => (foreign.has(id) ? shared : library)
  return {
    thumbnail: (id: string, version?: string | null) => of(id).thumbnail(id, version),
    preview: (id: string, version?: string | null) => of(id).preview(id, version),
    video: (id: string, codecs: readonly string[]) => of(id).video(id, codecs),
  }
}
