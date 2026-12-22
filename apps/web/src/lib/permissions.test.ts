import { describe, expect, it } from 'vitest'

import { mayDeletePermanently, moveBlock, type Viewer } from './permissions'

const viewer: Viewer = { userId: 'anna', personalLibraryId: 'mine', sharedLibraryId: 'ours' }
const personal = { libraryId: 'mine', contributorId: 'anna' }
const sharedByMe = { libraryId: 'ours', contributorId: 'anna' }
const sharedByBen = { libraryId: 'ours', contributorId: 'ben' }

describe('moveBlock', () => {
  it('moves personal assets into the shared library', () => {
    expect(moveBlock([personal], 'shared', viewer)).toBeUndefined()
    expect(moveBlock([personal, sharedByBen], 'shared', viewer)).toBeUndefined()
    expect(moveBlock([sharedByMe, sharedByBen], 'shared', viewer)).toBe('already_there')
  })

  it('moves shared assets back only for their contributor', () => {
    expect(moveBlock([sharedByMe, personal], 'personal', viewer)).toBeUndefined()
    expect(moveBlock([sharedByMe, sharedByBen], 'personal', viewer)).toBe('not_contributor')
    expect(moveBlock([personal], 'personal', viewer)).toBe('already_there')
  })

  it('moves nothing without a shared library', () => {
    const alone = { userId: 'anna', personalLibraryId: 'mine' }
    expect(moveBlock([personal], 'shared', alone)).toBe('no_shared_library')
    expect(moveBlock([personal], 'personal', alone)).toBe('no_shared_library')
  })
})

describe('mayDeletePermanently', () => {
  it('lets the owner of a personal library and the contributor of a shared asset delete for good', () => {
    expect(mayDeletePermanently(personal, viewer)).toBe(true)
    expect(mayDeletePermanently(sharedByMe, viewer)).toBe(true)
    expect(mayDeletePermanently(sharedByBen, viewer)).toBe(false)
  })
})
