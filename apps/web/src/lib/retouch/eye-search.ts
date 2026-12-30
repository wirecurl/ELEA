import type { RedEye } from '@/lib/api/schema.gen'
import { partOf, sizeOf, type Source } from '@/lib/color/painter'
import type { Space } from '@/lib/color/space'

import { EYE_RADII } from './eyes'
import type { Aim } from './module'
import { requestEye } from './requests'

/** Where a pupil is looked for, in parts of the longer side of the photo. */
export type Place = Pick<Aim, 'at' | 'reach'>

/** From which radius on a pupil in a preview is found as surely as in the file, in pixels. No preview is as good as that. */
const SURE = 4
/** The largest that is looked for in the file, which may be larger than the preview has told. */
const MOST = 2 * SURE

const longOf = (picture: Source) => {
  const { width, height } = sizeOf(picture)
  return Math.max(width, height)
}

function find(picture: Source, { at, reach }: Place, most: number, space: Space): Promise<RedEye | undefined> {
  return requestEye({ size: sizeOf(picture), at, reach, most }, (area) => {
    const pixels = partOf(picture, area, space)
    if (!pixels) throw new Error('no canvas for the photo')
    return { area, data: new Uint8ClampedArray(pixels.data) }
  })
}

/**
 * The pupil at a place in the `preview` of a photo, and whether that is `sure`. A small one may be missed or wrong
 * there, even in a preview as large as the photo, which has lost some of its colour.
 */
export async function findInPreview(
  preview: Source,
  place: Place,
  space: Space,
): Promise<{ eye?: RedEye; sure: boolean }> {
  const eye = await find(preview, place, EYE_RADII[1], space)
  const side = longOf(preview)
  // What is drawn reaches a pixel further than the pupil, and a quarter of that.
  return { eye, sure: eye !== undefined && eye.radius * side >= (SURE + 1) * 1.25 }
}

/** The pupil at a place in the file of a photo, whose preview is `side` pixels long and has no large one there. */
export const findInFile = (
  file: HTMLImageElement,
  place: Place,
  preview: Source,
  space: Space,
): Promise<RedEye | undefined> => find(file, place, MOST / longOf(preview), space)
