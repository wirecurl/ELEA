import { shownResource } from '@/components/viewer/resource'
import { isNeutral } from '@/lib/adjustments'
import { uneditedPreviewUrl, uneditedThumbnailUrl } from '@/lib/api/endpoints'
import type { Asset, PhotoEdit, Vignette } from '@/lib/api/schema.gen'
import { type Lut, LUT_SIZE, SMALL_LUT_SIZE } from '@/lib/color/lut'
import { requestLut } from '@/lib/color/luts'
import { needsDetail } from '@/lib/color/local'
import { cut, findDetail, painterFor } from '@/lib/color/painter'
import { drawVignette } from '@/lib/color/vignette'
import { draftOf, photoSize, pixelsOf, turnedSize } from '@/lib/photo-edit'

/** The quality of the pictures the browser keeps; they are looked at for seconds. */
const QUALITY = 0.92

/** An edit as the browser draws it, much like the server's picture of it. */
export interface Drawing {
  picture: Blob
  /** The width over the height of the server's picture. */
  aspect: number
}

/** The photo with its light and colour as a source to draw from. */
function developed(image: HTMLImageElement, lut: Lut): { canvas: HTMLCanvasElement; dispose: () => void } | undefined {
  for (const soft of [false, true]) {
    const painter = painterFor(image, soft)
    painter?.draw(lut)
    // The graphics card may fail at any time and leaves black behind.
    if (painter && !painter.canvas.getContext('webgl2')?.isContextLost()) return painter
    painter?.dispose()
  }
  return undefined
}

/** Gives a finished picture its vignette. */
function lay(vignette: Vignette, canvas: HTMLCanvasElement): void {
  const context = canvas.getContext('2d')
  const picture = context?.getImageData(0, 0, canvas.width, canvas.height)
  if (!context || !picture) return
  drawVignette(picture, vignette)
  context.putImageData(picture, 0, 0)
}

/**
 * Draws a photo with an edit from the preview of its file, or from the thumbnail when it is only to be shown as `small`
 * as that; `undefined` when its picture or its look is not to be had.
 */
export async function drawEdit(asset: Asset, edit: PhotoEdit, small: boolean): Promise<Drawing | undefined> {
  const image = new Image()
  image.src = small ? uneditedThumbnailUrl(asset.id) : uneditedPreviewUrl(asset.id)
  const { adjustments = {} } = edit
  const plain = isNeutral(adjustments)
  const [lut, loaded] = await Promise.all([
    plain ? undefined : requestLut(adjustments, small ? SMALL_LUT_SIZE : LUT_SIZE, small ? 'previews' : 'rest'),
    image.decode().then(
      () => true,
      () => false,
    ),
  ])
  if (!loaded || (!plain && !lut)) return undefined
  if (lut && needsDetail(lut)) await findDetail(image)
  const size = photoSize(shownResource(asset), { width: image.naturalWidth, height: image.naturalHeight })
  const crop = pixelsOf(edit.crop, turnedSize(size, edit.quarterTurns))
  const source = lut && developed(image, lut)
  if (lut && !source) return undefined
  // No larger than the picture it is drawn from has it.
  const side =
    Math.max(crop.width, crop.height) * Math.min(1, (source?.canvas.width ?? image.naturalWidth) / size.width)
  // Without a table the colours outside sRGB stay as they are.
  const canvas = cut(source?.canvas ?? image, draftOf(edit, size), size, side, lut ? {} : { colorSpace: 'display-p3' })
  source?.dispose()
  if (canvas && adjustments.vignette) lay(adjustments.vignette, canvas)
  const picture = await new Promise<Blob | null>((resolve) => {
    if (canvas) canvas.toBlob(resolve, 'image/jpeg', QUALITY)
    else resolve(null)
  })
  return picture ? { picture, aspect: crop.width / crop.height } : undefined
}
