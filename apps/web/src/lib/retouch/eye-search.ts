import type { RedEye } from '@/lib/api/schema.gen'
import { partOf, sizeOf, type Source } from '@/lib/color/painter'
import type { Space } from '@/lib/color/space'

import type { Aim, FoundEye } from './module'
import { requestEye } from './requests'

/** Where a pupil is looked for, in parts of the longer side of the photo. */
export type Place = Pick<Aim, 'at' | 'reach'>

function find(picture: Source, { at, reach }: Place, space: Space, unsure?: number): Promise<FoundEye> {
  return requestEye({ size: sizeOf(picture), at, reach, unsure }, (area) => {
    const pixels = partOf(picture, area, space)
    if (!pixels) throw new Error('no canvas for the photo')
    return { area, data: new Uint8ClampedArray(pixels.data) }
  })
}

/** The pupil at a place in the `preview` of a photo, and whether that is `sure`: otherwise its file has to tell. */
export const findInPreview = (preview: Source, place: Place, space: Space): Promise<FoundEye> =>
  find(preview, place, space)

/** The pupil at a place in the file of a photo, whose `preview` was not sure. */
export async function findInFile(
  file: HTMLImageElement,
  place: Place,
  preview: Source,
  space: Space,
): Promise<RedEye | undefined> {
  const { width, height } = sizeOf(preview)
  const { eye } = await find(file, place, space, Math.max(width, height))
  return eye
}
