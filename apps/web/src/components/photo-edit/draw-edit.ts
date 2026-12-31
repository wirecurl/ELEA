import type { QueryClient } from '@tanstack/react-query'

import { shownResource } from '@/components/viewer/resource'
import { uneditedPreviewUrl, uneditedThumbnailUrl, uneditedWidePreviewUrl } from '@/lib/api/endpoints'
import type { Adjustments, Asset, PhotoEdit } from '@/lib/api/schema.gen'
import { finish } from '@/lib/color/finish'
import { type Lut, LUT_SIZE, SMALL_LUT_SIZE } from '@/lib/color/lut'
import { requestLut } from '@/lib/color/luts'
import { cut, painterFor, type Source, withMaps } from '@/lib/color/painter'
import { spaceOf } from '@/lib/color/source-space'
import { withDetail } from '@/lib/detail/detailed'
import { draftOf, isKnown, isPlain, photoSize, pixelsOf, turnedSize } from '@/lib/photo-edit'
import { lightAtHand } from '@/lib/relight/light'
import { lightUnder, withRetouch } from '@/lib/retouch/retouched'
import { holdsWide, loadWidePreview } from '@/lib/wide-preview'

/** The quality of the pictures the browser keeps; they are looked at for seconds. */
const QUALITY = 0.92

/** An edit as the browser draws it, much like the server's picture of it. */
export interface Drawing {
  picture: Blob
  /** The width over the height of the server's picture. */
  aspect: number
}

/** The photo with its light and colour as a source to draw from. */
function developed(image: Source, lut: Lut): { canvas: HTMLCanvasElement; dispose: () => void } | undefined {
  for (const soft of [false, true]) {
    const painter = painterFor(image, soft)
    if (painter?.draw(lut)) return painter
    painter?.dispose()
  }
  return undefined
}

/** Gives a picture its vignette and grain. */
function lay(adjustments: Adjustments, canvas: HTMLCanvasElement): void {
  const context = canvas.getContext('2d')
  const picture = context?.getImageData(0, 0, canvas.width, canvas.height)
  if (!context || !picture) return
  finish(picture, adjustments)
  context.putImageData(picture, 0, 0)
}

/**
 * Draws a photo with an edit from the preview of its file, or from the thumbnail when it is only to be shown as `small`
 * as that; `undefined` when its picture, its look, its retouching, its detail or the subject of its masks are not to be
 * had, or this version does not know what the edit does. An edit that starts from the light of the sensor is only nearly
 * right until the server has that.
 */
export async function drawEdit(
  asset: Asset,
  edit: PhotoEdit,
  small: boolean,
  queryClient: QueryClient,
): Promise<Drawing | undefined> {
  if (!isKnown(edit)) return undefined
  const image = new Image()
  image.src = small ? uneditedThumbnailUrl(asset.id) : uneditedPreviewUrl(asset.id)
  const { adjustments = {} } = edit
  const loaded = await image.decode().then(
    () => true,
    () => false,
  )
  if (!loaded) return undefined
  const natural = { width: image.naturalWidth, height: image.naturalHeight }
  const shown = shownResource(asset)
  const size = photoSize(shown, natural)
  const plain = isPlain(edit)
  // The editor had it made. Only light, colour and red eyes are drawn differently from it.
  const wide =
    shown && !small && !(plain && !edit.eyes?.length) && holdsWide()
      ? await loadWidePreview(uneditedWidePreviewUrl(asset.id, shown.id))
      : undefined
  const photo = await withRetouch<Source>(wide ?? image, edit)
    // Neither is to be seen in a small picture.
    .then((healed) => (small ? healed : withDetail(healed, adjustments, size.width)))
    .catch(() => undefined)
  if (!photo) return undefined
  // Among many small pictures the server's own is soon there.
  const light = edit.raw && shown && !small ? await lightAtHand(queryClient, asset, shown.id) : undefined
  const made = plain
    ? undefined
    : await requestLut(
        edit,
        small ? SMALL_LUT_SIZE : LUT_SIZE,
        natural,
        spaceOf(photo),
        small ? 'previews' : 'rest',
        light && (await lightUnder(photo, light)),
      )
  const lut = made && (await withMaps(photo, made, asset.id).catch(() => undefined))
  if (!plain && !lut) return undefined
  const crop = pixelsOf(edit.crop, turnedSize(size, edit.quarterTurns))
  const source = lut && developed(photo, lut)
  if (lut && !source) return undefined
  // No larger than the picture it is drawn from has it.
  const side =
    Math.max(crop.width, crop.height) * Math.min(1, (source?.canvas.width ?? image.naturalWidth) / size.width)
  // Without a table the colours outside sRGB stay as they are.
  const canvas = cut(source?.canvas ?? photo, draftOf(edit, size), size, side, lut ? {} : { colorSpace: 'display-p3' })
  source?.dispose()
  if (canvas && (adjustments.vignette?.amount || adjustments.grain?.amount)) lay(adjustments, canvas)
  const picture = await new Promise<Blob | null>((resolve) => {
    if (canvas) canvas.toBlob(resolve, 'image/jpeg', QUALITY)
    else resolve(null)
  })
  return picture ? { picture, aspect: crop.width / crop.height } : undefined
}
