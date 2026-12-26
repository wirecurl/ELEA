import type { Collection, CollectionSummary } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

const NAMES = {
  recentlyAdded: m.collection_recently_added,
  recentlyEdited: m.collection_recently_edited,
  takenByMe: m.collection_taken_by_me,
  videos: m.collection_videos,
  livePhotos: m.collection_live_photos,
  selfies: m.collection_selfies,
  panoramas: m.collection_panoramas,
  bursts: m.collection_bursts,
  screenshots: m.collection_screenshots,
  raw: m.collection_raw,
  documents: m.collection_documents,
  receipts: m.collection_receipts,
  handwriting: m.collection_handwriting,
  illustrations: m.collection_illustrations,
  qrCodes: m.collection_qr_codes,
} as const satisfies Record<Collection, () => string>

/** Every collection, in the order they are listed in. */
export const COLLECTIONS = Object.keys(NAMES) as Collection[] // The keys of the record above.

export const collectionName = (collection: Collection) => NAMES[collection]()

const FOR_YOU: readonly Collection[] = ['recentlyAdded', 'recentlyEdited', 'takenByMe']
const CONTENT: readonly Collection[] = ['documents', 'receipts', 'handwriting', 'illustrations', 'qrCodes']

/** The collections that hold something under their headings, without a heading that would have none. */
export const inGroups = (collections: readonly CollectionSummary[]) =>
  [
    {
      key: 'forYou',
      name: m.collections_for_you(),
      collections: collections.filter(({ collection }) => FOR_YOU.includes(collection)),
    },
    {
      key: 'mediaTypes',
      name: m.collections_media_types(),
      collections: collections.filter(({ collection }) => ![...FOR_YOU, ...CONTENT].includes(collection)),
    },
    {
      key: 'content',
      name: m.collections_content(),
      collections: collections.filter(({ collection }) => CONTENT.includes(collection)),
    },
  ].filter((group) => group.collections.length > 0)

/** The collection an address names. */
export const collectionOf = (text: unknown): Collection | undefined =>
  COLLECTIONS.find((collection) => collection === text)
