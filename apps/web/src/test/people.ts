import type { AssetFace, PersonSummary } from '@/lib/api/schema.gen'

import { personal } from './timeline'

export const personId = (n: number) => `01890a5d-ac96-774b-bcce-b30209a${String(n).padStart(5, '0')}`
export const faceId = (n: number) => `01890a5d-ac96-774b-bcce-b30209f${String(n).padStart(5, '0')}`

/** A person of the personal library, shown by the face of the same number. */
export const person = (n: number, name: string | null, extra: Partial<PersonSummary> = {}): PersonSummary => ({
  id: personId(n),
  libraryId: personal.id,
  name,
  hidden: false,
  coverFaceId: faceId(n),
  photoCount: n,
  ...extra,
})

/** The place of a face the edit of its photo cut off the picture. */
export const cutAway = { left: 1, top: 0.2, width: 0, height: 0.1 }

/** A face the server found near the top left corner. */
export const face = (n: number, extra: Partial<AssetFace> = {}): AssetFace => ({
  id: faceId(n),
  left: 0.1,
  top: 0.1,
  width: 0.1,
  height: 0.1,
  drawn: false,
  person: null,
  suggestion: null,
  ...extra,
})
