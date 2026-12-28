import { drawnIn, sizeOf } from '@/lib/color/painter'
import { countAsWide } from '@/lib/color/source-space'

const WIDE: CanvasRenderingContext2DSettings = { colorSpace: 'display-p3' }

let answer: boolean | undefined

/** Whether canvases of this browser keep colours beyond sRGB and give them back as they are. */
export const holdsWide = (): boolean => (answer ??= keepsRed())

function keepsRed(): boolean {
  const canvas = document.createElement('canvas')
  canvas.width = 1
  canvas.height = 1
  const context = canvas.getContext('2d', WIDE)
  if (!context) return false
  // One that does not know this colour stays with black.
  context.fillStyle = 'color(display-p3 1 0 0)'
  context.fillRect(0, 0, 1, 1)
  const { data, colorSpace } = context.getImageData(0, 0, 1, 1, WIDE)
  return colorSpace === 'display-p3' && data[0] === 255 && data[1] === 0 && data[2] === 0
}

/**
 * Loads the preview of a photo in Display P3 to draw its edits from. `undefined` when it is not to be had; then the usual
 * one has to do.
 */
export async function loadWidePreview(url: string, signal?: AbortSignal): Promise<HTMLCanvasElement | undefined> {
  const image = new Image()
  signal?.addEventListener('abort', () => (image.src = ''))
  image.src = url
  const isLoaded = await image.decode().then(
    () => true,
    () => false,
  )
  return isLoaded && !signal?.aborted ? countAsWide(drawnIn(image, sizeOf(image), WIDE)) : undefined
}
