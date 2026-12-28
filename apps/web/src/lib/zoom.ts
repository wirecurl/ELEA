import { isShortcut, type Key, writes } from './shortcuts'

/**
 * The zoom and pan of a photo in a pane, as the viewer and the comparison of duplicates show it. A view is relative
 * to the photo, not to a pane: how many times larger than fitting it is shown, and which point of it (0 to 1 across
 * and down) is at the centre. Two copies of a photo at different resolutions or with slightly different aspect ratios
 * thereby show the same spot, as the comparison's panes do.
 */
export interface View {
  scale: number
  x: number
  y: number
}

/** A pane in CSS pixels and the aspect ratio (width / height) of the photo it shows. */
export interface Frame {
  width: number
  height: number
  aspect: number
}

export const FIT: View = { scale: 1, x: 0.5, y: 0.5 }

/** The most a photo is enlarged beyond fitting: an 8000 pixel wide photo still shows each pixel as a few. */
export const MAX_SCALE = 32

/** The key that zooms in close and back, as a double click does. */
export const TOGGLE_KEY = 'Z'

/** How much one press of a zoom key enlarges or shrinks. */
export const STEP = 2

/** How far a double click or tap zooms in, as the desktop app does. */
export const CLOSE_UP = 2.5

/** Formats every browser decodes in an `<img>`; HEIC and RAW files stay at their preview. */
export const DECODED = new Set(['image/jpeg', 'image/png', 'image/webp', 'image/avif', 'image/gif'])

/** The photo's size when it fits the pane. */
export function fitted(frame: Frame): { width: number; height: number } {
  if (frame.width <= 0 || frame.height <= 0 || !(frame.aspect > 0)) return { width: 0, height: 0 }
  return frame.width / frame.height > frame.aspect
    ? { width: frame.height * frame.aspect, height: frame.height }
    : { width: frame.width, height: frame.width / frame.aspect }
}

/** Whether two photos of these aspect ratios show larger one above the other in a room than beside each other. */
export function fitsStacked(room: { width: number; height: number }, aspects: readonly [number, number]): boolean {
  const area = (width: number, height: number) =>
    aspects.map((aspect) => fitted({ width, height, aspect })).reduce((sum, size) => sum + size.width * size.height, 0)
  return area(room.width, room.height / 2) > area(room.width / 2, room.height)
}

/** Keeps the scale between fitting and {@link MAX_SCALE} and the photo's edges outside the pane once it is larger. */
export function clamp(view: View, frame: Frame): View {
  const scale = Math.min(MAX_SCALE, Math.max(1, Number.isFinite(view.scale) ? view.scale : 1))
  const size = fitted(frame)
  const axis = (centre: number, shown: number, pane: number) => {
    if (shown <= pane || shown === 0) return 0.5
    const half = pane / shown / 2
    return Math.min(1 - half, Math.max(half, Number.isFinite(centre) ? centre : 0.5))
  }
  return {
    scale,
    x: axis(view.x, size.width * scale, frame.width),
    y: axis(view.y, size.height * scale, frame.height),
  }
}

/** Where the photo sits in the pane, in CSS pixels from its top left corner. */
export function placement(view: View, frame: Frame): { left: number; top: number; width: number; height: number } {
  const size = fitted(frame)
  const width = size.width * view.scale
  const height = size.height * view.scale
  return { left: frame.width / 2 - view.x * width, top: frame.height / 2 - view.y * height, width, height }
}

/** Scales by `factor` around `point` in the pane, which keeps the spot of the photo under it. */
export function zoomAt(view: View, frame: Frame, factor: number, point: { x: number; y: number }): View {
  const size = fitted(frame)
  if (size.width === 0 || !(factor > 0)) return view
  const scale = Math.min(MAX_SCALE, Math.max(1, view.scale * factor))
  const offsetX = point.x - frame.width / 2
  const offsetY = point.y - frame.height / 2
  const spotX = view.x + offsetX / (size.width * view.scale)
  const spotY = view.y + offsetY / (size.height * view.scale)
  return clamp({ scale, x: spotX - offsetX / (size.width * scale), y: spotY - offsetY / (size.height * scale) }, frame)
}

/** Scales by `factor` around the pane's centre, as the zoom keys do. */
export const zoomBy = (view: View, frame: Frame, factor: number) =>
  zoomAt(view, frame, factor, { x: frame.width / 2, y: frame.height / 2 })

/** A double click or tap at `point`: in to `scale` there, or back out to fitting when zoomed in already. */
export const toggleAt = (view: View, frame: Frame, point: { x: number; y: number }, scale = CLOSE_UP) =>
  view.scale > 1 ? FIT : zoomAt(view, frame, scale / view.scale, point)

/** {@link toggleAt} at the pane's centre, as the key does it. */
export const toggle = (view: View, frame: Frame, scale?: number) =>
  toggleAt(view, frame, { x: frame.width / 2, y: frame.height / 2 }, scale)

/** How far a double click goes in where photos are compared, of which `actual` times is every pixel. */
export const closeUpOf = (actual: number) => Math.max(2, actual)

/** What a zoom key does to a view, if the key is one; `closeUp` is how far a double click goes in there. */
export function zoomOfKey(event: Key, closeUp?: number): ((view: View, frame: Frame) => View) | undefined {
  if (event.altKey) return undefined
  if (writes(event, '+') || writes(event, '=')) return (view, frame) => zoomBy(view, frame, STEP)
  if (writes(event, '-')) return (view, frame) => zoomBy(view, frame, 1 / STEP)
  if (writes(event, '0')) return () => FIT
  return isShortcut(event, TOGGLE_KEY) ? (view, frame) => toggle(view, frame, closeUp) : undefined
}

/** Two fingers around `middle` that went on by `x` and `y` and are `factor` times as far apart. */
export const pinched = (
  view: View,
  frame: Frame,
  middle: { x: number; y: number },
  factor: number,
  { x, y }: { x: number; y: number },
) => pan(zoomAt(view, frame, factor, middle), frame, x, y)

/** On the way from one view to another, 0 to 1 of it: the edges of the photo go there evenly. */
export function glide(from: View, to: View, frame: Frame, part: number): View {
  const [start, end] = [placement(from, frame), placement(to, frame)]
  const mix = (a: number, b: number) => a + (b - a) * part
  const [width, height] = [mix(start.width, end.width), mix(start.height, end.height)]
  if (width === 0 || height === 0) return to
  return {
    scale: mix(from.scale, to.scale),
    x: (frame.width / 2 - mix(start.left, end.left)) / width,
    y: (frame.height / 2 - mix(start.top, end.top)) / height,
  }
}

/**
 * How a photo laid out to fit the pane moves to show `view`: by `x`, `y` and then `scale`, from its top left
 * corner.
 */
export function zoomTransform(view: View, frame: Frame): { x: number; y: number; scale: number } {
  const fit = placement(FIT, frame)
  const shown = placement(view, frame)
  return { x: shown.left - fit.left, y: shown.top - fit.top, scale: view.scale }
}

/** Moves the photo by the pointer's movement in CSS pixels. */
export function pan(view: View, frame: Frame, dx: number, dy: number): View {
  const size = fitted(frame)
  if (size.width === 0) return view
  return clamp(
    { ...view, x: view.x - dx / (size.width * view.scale), y: view.y - dy / (size.height * view.scale) },
    frame,
  )
}

/** The scale at which one pixel of a photo `pixels` wide covers one pixel of the screen. */
export function actualScale(frame: Frame, pixels: number, devicePixelRatio: number): number {
  const size = fitted(frame)
  return size.width > 0 && pixels > 0 ? pixels / (size.width * devicePixelRatio) : 1
}

/** The largest side of the preview the server renders. */
const PREVIEW_SIZE = 2048

/** How many pixels wide the preview of a photo `width` by `height` is: it fits {@link PREVIEW_SIZE}, never enlarged. */
export function previewWidth(width: number, height: number): number {
  const largest = Math.max(width, height)
  return largest <= PREVIEW_SIZE ? width : Math.round((width * PREVIEW_SIZE) / largest)
}

/**
 * Whether the pane shows more screen pixels across than the preview has, so only the original shows the detail;
 * the original must be larger than the preview for that to help.
 */
export function needsOriginal(
  view: View,
  frame: Frame,
  original: { width: number; height: number },
  devicePixelRatio: number,
): boolean {
  const preview = previewWidth(original.width, original.height)
  return original.width > preview && fitted(frame).width * view.scale * devicePixelRatio > preview
}
