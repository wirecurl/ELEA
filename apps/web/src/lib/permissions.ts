import type { LibraryKind } from '@/lib/api/schema.gen'

/** Where an asset is and who brought it there. */
export interface Placed {
  libraryId: string
  contributorId: string
}

/** The user and the libraries they see. */
export interface Viewer {
  userId: string
  personalLibraryId: string
  /** Absent while the user is not a member of the shared library. */
  sharedLibraryId?: string
}

/** Why assets cannot move into a library. */
export type MoveBlock = 'no_shared_library' | 'already_there' | 'not_contributor'

/** The libraries assets move between, in the order the move menus list them. */
export const LIBRARY_KINDS = ['shared', 'personal'] as const satisfies readonly LibraryKind[]

/**
 * Whether the assets can all move into `target`: into the shared library from the personal one, back only by their
 * contributor. Assets in the target already stay as they are, so only a selection lying wholly there is refused.
 */
export function moveBlock(assets: readonly Placed[], target: LibraryKind, viewer: Viewer): MoveBlock | undefined {
  if (viewer.sharedLibraryId === undefined) return 'no_shared_library'
  const targetId = target === 'shared' ? viewer.sharedLibraryId : viewer.personalLibraryId
  if (assets.every((asset) => asset.libraryId === targetId)) return 'already_there'
  if (
    target === 'personal' &&
    assets.some((asset) => asset.libraryId === viewer.sharedLibraryId && asset.contributorId !== viewer.userId)
  ) {
    return 'not_contributor'
  }
  return undefined
}

/** Only the contributor deletes an asset of the shared library for good; in a personal library, its owner. */
export const mayDeletePermanently = (asset: Placed, viewer: Viewer) =>
  asset.libraryId === viewer.personalLibraryId || asset.contributorId === viewer.userId
