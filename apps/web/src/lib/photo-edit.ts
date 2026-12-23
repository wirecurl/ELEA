import type { Adjustments, AssetResource, CropArea, EditStyle, PhotoEdit } from '@/lib/api/schema.gen'

import { isNeutral, sameAdjustments, tidy } from './adjustments'
import { sameStyle, tidyStyle } from './edit-style'

/*
 * An edit while it is made, and its geometry. What the numbers of an edit mean is defined in the protocol crate (`edit.rs`); the
 * server draws the same picture from them.
 */

export const MAX_STRAIGHTEN = 45
export const STRAIGHTEN_STEP = 0.1
/** The fewest pixels a crop keeps per side, or all of a side that is shorter. */
const MIN_CROP = 64
/** Far below a pixel: a crop lying on an edge may still slide along it. */
const HAIR = 1e-6

const WHOLE: CropArea = { left: 0, top: 0, width: 1, height: 1 }

export const UNEDITED: PhotoEdit = { mirrored: false, quarterTurns: 0, straighten: 0, crop: WHOLE }

export interface Size {
  width: number
  height: number
}

export interface Rect extends Size {
  left: number
  top: number
}

/** The ratios a crop can keep, with the longer side over the shorter one; `original` is that of the photo. */
const RATIOS = { free: undefined, original: undefined, square: 1, '4:3': 4 / 3, '3:2': 3 / 2, '16:9': 16 / 9 }

export type Ratio = keyof typeof RATIOS

/** An edit while it is made. */
export interface Draft {
  mirrored: boolean
  quarterTurns: number
  straighten: number
  /**
   * The crop as last drawn by hand. The ratio and the angle only narrow it down for as long as they are chosen, so
   * trying them out loses nothing.
   */
  area: CropArea
  ratio: Ratio
  /** Whether the crop is taller than wide, for the ratios with a longer side. */
  upright: boolean
  /** Light and colour. */
  adjustments: Adjustments
  /** The style that is in them. */
  style?: EditStyle
}

/** How a photo is shown, and the style that is in it. */
export interface EditState {
  edit: PhotoEdit
  style?: EditStyle | null
}

/** The side or corner of a crop that is dragged: -1 for its left or top, 1 for its right or bottom, 0 for neither. */
export interface Grip {
  x: -1 | 0 | 1
  y: -1 | 0 | 1
}

/** The photo's size after its quarter turns, which the crop is measured in. */
export const turnedSize = (size: Size, quarterTurns: number): Size =>
  quarterTurns % 2 === 1 ? { width: size.height, height: size.width } : size

const toPixels = (area: CropArea, { width, height }: Size): Rect => ({
  left: area.left * width,
  top: area.top * height,
  width: area.width * width,
  height: area.height * height,
})

const limited = (value: number, most: number) => Math.min(Math.max(value, 0), most)

function toFractions(rect: Rect, { width, height }: Size): CropArea {
  const left = limited(rect.left / width, 1)
  const top = limited(rect.top / height, 1)
  return { left, top, width: limited(rect.width / width, 1 - left), height: limited(rect.height / height, 1 - top) }
}

const smallest = (side: number) => Math.min(MIN_CROP, side)

/**
 * How far a crop reaches over each of its limits: the frame, and the edges of the photo turned inside it. All of them
 * are linear in the crop's sides, which {@link advance} relies on.
 */
function excess({ left, top, width, height }: Rect, frame: Size, straighten: number): number[] {
  const angle = (straighten * Math.PI) / 180
  const [sin, cos] = [Math.sin(angle), Math.cos(angle)]
  const over = [-left, -top, left + width - frame.width, top + height - frame.height]
  if (straighten === 0) return over
  for (const cornerX of [left, left + width]) {
    for (const cornerY of [top, top + height]) {
      const x = cornerX - frame.width / 2
      const y = cornerY - frame.height / 2
      const across = x * cos + y * sin
      const down = y * cos - x * sin
      over.push(across - frame.width / 2, -across - frame.width / 2)
      over.push(down - frame.height / 2, -down - frame.height / 2)
    }
  }
  return over
}

const tooSmall = ({ width, height }: Rect, frame: Size) => [
  smallest(frame.width) - width,
  smallest(frame.height) - height,
]

/** As far from `from` towards `to` as the limits allow. */
function advance(from: Rect, to: Rect, limits: (rect: Rect) => number[]): Rect {
  const before = limits(from)
  const part = limits(to).reduce((least, after, index) => {
    if (after <= HAIR) return least
    const start = Math.min(before[index] ?? 0, 0)
    return Math.min(least, start / (start - after))
  }, 1)
  const mix = (a: number, b: number) => a + (b - a) * part
  return {
    left: mix(from.left, to.left),
    top: mix(from.top, to.top),
    width: mix(from.width, to.width),
    height: mix(from.height, to.height),
  }
}

const around = (x: number, y: number, width: number, height: number): Rect => ({
  left: x - width / 2,
  top: y - height / 2,
  width,
  height,
})

/** The crop inside the straightened photo: as large as fits, and as close to where it was as it then can be. */
function fit(rect: Rect, frame: Size, straighten: number): Rect {
  const limits = (candidate: Rect) => excess(candidate, frame, straighten)
  const [middleX, middleY] = [frame.width / 2, frame.height / 2]
  const { width, height } = advance(
    around(middleX, middleY, 0, 0),
    around(middleX, middleY, rect.width, rect.height),
    limits,
  )
  const [x, y] = [rect.left + rect.width / 2, rect.top + rect.height / 2]
  return advance(around(middleX, middleY, width, height), around(x, y, width, height), limits)
}

/** The width over the height that the draft keeps its crop to, if any. */
function aspectOf({ ratio, upright }: Draft, frame: Size): number | undefined {
  if (ratio === 'free') return undefined
  const long = RATIOS[ratio] ?? Math.max(frame.width, frame.height) / Math.min(frame.width, frame.height)
  return upright ? 1 / long : long
}

/** The largest crop of `aspect` inside `rect`, or the smallest there may be. */
function reshape(rect: Rect, aspect: number, frame: Size): Rect {
  const width = Math.min(rect.width, rect.height * aspect)
  const height = width / aspect
  const grown = Math.max(1, smallest(frame.width) / width, smallest(frame.height) / height)
  return around(rect.left + rect.width / 2, rect.top + rect.height / 2, width * grown, height * grown)
}

/** The crop of a draft, in pixels of the turned photo. */
export function cropOf(draft: Draft, size: Size): Rect {
  const frame = turnedSize(size, draft.quarterTurns)
  const area = toPixels(draft.area, frame)
  const aspect = aspectOf(draft, frame)
  return fit(aspect === undefined ? area : reshape(area, aspect, frame), frame, draft.straighten)
}

export const settingsOf = (draft: Draft, size: Size): PhotoEdit => ({
  mirrored: draft.mirrored,
  quarterTurns: draft.quarterTurns,
  straighten: draft.straighten,
  crop: toFractions(cropOf(draft, size), turnedSize(size, draft.quarterTurns)),
  ...(!isNeutral(draft.adjustments) && { adjustments: tidy(draft.adjustments) }),
})

export const stateOf = (draft: Draft, size: Size): EditState => ({ edit: settingsOf(draft, size), style: draft.style })

export function draftOf(edit: PhotoEdit, size: Size, style?: EditStyle | null): Draft {
  const { width, height } = toPixels(edit.crop, turnedSize(size, edit.quarterTurns))
  return {
    mirrored: edit.mirrored,
    quarterTurns: edit.quarterTurns,
    straighten: edit.straighten,
    area: edit.crop,
    ratio: 'free',
    upright: height > width,
    adjustments: edit.adjustments ?? {},
    style: style ? tidyStyle(style) : undefined,
  }
}

const NEAR = 1e-6

export function sameEdit(a: PhotoEdit, b: PhotoEdit): boolean {
  const numbers = ({ quarterTurns, straighten, crop }: PhotoEdit) => [
    quarterTurns,
    straighten,
    crop.left,
    crop.top,
    crop.width,
    crop.height,
  ]
  const others = numbers(b)
  return (
    a.mirrored === b.mirrored &&
    numbers(a).every((number, index) => Math.abs(number - (others[index] ?? 0)) < NEAR) &&
    sameAdjustments(a.adjustments, b.adjustments)
  )
}

/** Whether two states are the same. A style that leaves the photo as its file is none. */
export const sameState = (a: EditState, b: EditState): boolean =>
  sameEdit(a.edit, b.edit) && (sameEdit(a.edit, UNEDITED) || sameStyle(a.style ?? undefined, b.style ?? undefined))

/** Turns what the draft shows clockwise by a quarter. */
function quarter(draft: Draft): Draft {
  const { left, top, width, height } = draft.area
  return {
    ...draft,
    quarterTurns: (draft.quarterTurns + 1) % 4,
    area: { left: Math.max(1 - top - height, 0), top: left, width: height, height: width },
    upright: !draft.upright,
  }
}

export const turn = (draft: Draft, quarters: 1 | 3): Draft =>
  quarters === 1 ? quarter(draft) : quarter(quarter(quarter(draft)))

/** Flips what the draft shows left to right: its turns and its angle go the other way round. */
export const mirror = (draft: Draft): Draft => ({
  ...draft,
  mirrored: !draft.mirrored,
  quarterTurns: (4 - draft.quarterTurns) % 4,
  straighten: 0 - draft.straighten,
  area: { ...draft.area, left: Math.max(1 - draft.area.left - draft.area.width, 0) },
})

/** Whether the photo is large enough for the draft: a small one straightened far, or cut to 16:9, is not. */
function isPossible(draft: Draft, size: Size): boolean {
  const frame = turnedSize(size, draft.quarterTurns)
  return tooSmall(cropOf(draft, size), frame).every((missing) => missing <= HAIR)
}

/** Straightens by `degrees`, or as far towards it as the photo is large enough for. */
export function straightenTo(draft: Draft, size: Size, degrees: number): Draft {
  const steps = Math.round(limited(degrees + MAX_STRAIGHTEN, 2 * MAX_STRAIGHTEN) / STRAIGHTEN_STEP)
  const start = Math.round(MAX_STRAIGHTEN / STRAIGHTEN_STEP)
  const at = (step: number): Draft => ({ ...draft, straighten: step / 10 })
  let step = steps - start
  while (step !== 0 && !isPossible(at(step), size)) step -= Math.sign(step)
  return at(step)
}

/** Keeps the crop to `ratio` from now on, across or upright as it is; unchanged when the photo is too small for it. */
export function withRatio(draft: Draft, size: Size, ratio: Ratio): Draft {
  const { width, height } =
    ratio === 'original'
      ? turnedSize(size, draft.quarterTurns)
      : toPixels(draft.area, turnedSize(size, draft.quarterTurns))
  const next = { ...draft, ratio, upright: height > width }
  return isPossible(next, size) ? next : draft
}

export function withUpright(draft: Draft, size: Size, upright: boolean): Draft {
  const next = { ...draft, upright }
  return isPossible(next, size) ? next : draft
}

/** Whether the ratio of the draft has a longer side, so it can be across or upright. */
export const hasOrientation = ({ ratio }: Draft) => ratio !== 'free' && ratio !== 'square'

/** The draft with a crop drawn by hand, as {@link dragged} and {@link moved} make it. */
const drawn = (draft: Draft, size: Size, rect: Rect): Draft => ({
  ...draft,
  area: toFractions(rect, turnedSize(size, draft.quarterTurns)),
})

/** Goes from `rect` as far as each of `steps` can, one after the other, so it slides along an edge it meets. */
function slide(rect: Rect, steps: ((from: Rect) => Rect)[], limits: (rect: Rect) => number[]): Rect {
  return steps.reduce((from, step) => advance(from, step(from), limits), rect)
}

/** Moves the crop by pixels of the photo, as far as it stays inside. */
export function moved(draft: Draft, size: Size, x: number, y: number): Draft {
  const frame = turnedSize(size, draft.quarterTurns)
  const start = cropOf(draft, size)
  const across = (from: Rect) => ({ ...from, left: start.left + x })
  const down = (from: Rect) => ({ ...from, top: start.top + y })
  return drawn(
    draft,
    size,
    slide(start, [across, down, across], (rect) => excess(rect, frame, draft.straighten)),
  )
}

/** Drags a side or corner of the crop by pixels of the photo, as far as it stays inside and is not too small. */
export function dragged(draft: Draft, size: Size, grip: Grip, x: number, y: number): Draft {
  const frame = turnedSize(size, draft.quarterTurns)
  const start = cropOf(draft, size)
  const limits = (rect: Rect) => [...excess(rect, frame, draft.straighten), ...tooSmall(rect, frame)]
  const aspect = aspectOf(draft, frame)
  if (aspect === undefined) {
    const across = (from: Rect) => ({
      ...from,
      left: grip.x === -1 ? start.left + x : from.left,
      width: start.width + grip.x * x,
    })
    const down = (from: Rect) => ({
      ...from,
      top: grip.y === -1 ? start.top + y : from.top,
      height: start.height + grip.y * y,
    })
    return drawn(draft, size, slide(start, [across, down, across], limits))
  }
  const wider = start.width + grip.x * x
  const higher = (start.height + grip.y * y) * aspect
  const width = Math.max(0, grip.x === 0 ? higher : grip.y === 0 ? wider : Math.max(wider, higher))
  const height = width / aspect
  // The opposite side or corner stays; of a side, the middle does.
  const target = {
    left: start.left + ((1 - grip.x) / 2) * (start.width - width),
    top: start.top + ((1 - grip.y) / 2) * (start.height - height),
    width,
    height,
  }
  return drawn(draft, size, advance(start, target, limits))
}

/** The whole pixels of the turned photo that the server cuts out for a crop. */
export function pixelsOf(crop: CropArea, frame: Size): Rect {
  const side = (start: number, length: number, whole: number) => {
    const pixels = Math.max(1, Math.round(length * whole))
    return [Math.min(Math.round(start * whole), whole - pixels), pixels] as const
  }
  const [left, width] = side(crop.left, crop.width, frame.width)
  const [top, height] = side(crop.top, crop.height, frame.height)
  return { left, top, width, height }
}

/**
 * How the photo lies in the frame its crop is measured in, as the CSS function `matrix()` takes it, for an element of
 * the photo's size with its origin at the top left, everything `scale` times as large.
 */
export function photoMatrix(
  { mirrored, quarterTurns, straighten }: Pick<PhotoEdit, 'mirrored' | 'quarterTurns' | 'straighten'>,
  size: Size,
  scale = 1,
): [number, number, number, number, number, number] {
  const angle = ((straighten + 90 * quarterTurns) * Math.PI) / 180
  const flip = mirrored ? -1 : 1
  const [a, b, c, d] = [Math.cos(angle) * flip, Math.sin(angle) * flip, -Math.sin(angle), Math.cos(angle)]
  const frame = turnedSize(size, quarterTurns)
  const x = (frame.width - a * size.width - c * size.height) / 2
  const y = (frame.height - b * size.width - d * size.height) / 2
  return [a, b, c, d, x * scale, y * scale]
}

/** How much two ratios may differ by rounding a preview to whole pixels. */
const SAME_RATIO = 0.01

/**
 * The size of the photo an edit starts from. Its file says it exactly, unless what the server shows of the file, as of
 * some RAWs, is of another shape than the file; then only the preview tells.
 */
export function photoSize(file: Pick<AssetResource, 'width' | 'height'> | undefined, preview: Size): Size {
  const { width, height } = file ?? {}
  if (!width || !height) return preview
  const aspect = preview.width / preview.height
  if (Math.abs(width / height / aspect - 1) < SAME_RATIO) return { width, height }
  if (Math.abs(height / width / aspect - 1) < SAME_RATIO) return { width: height, height: width }
  return preview
}
