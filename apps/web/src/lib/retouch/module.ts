import type { RetouchPiece, RetouchSpot } from '@/lib/api/schema.gen'
import type { Rect, Size } from '@/lib/photo-edit'

/** Spots to be drawn on a photo of `size` pixels, as far as they are `within` a part of it. */
export interface Drawing {
  spots: readonly RetouchSpot[]
  size: Size
  within: Rect
}

/** The RGBA pixels of a part of a photo. */
export interface Part {
  area: Rect
  data: Uint8ClampedArray<ArrayBuffer>
}

/** The patches of a stroke, and how badly they fit: see POOR. */
export interface Found {
  pieces: RetouchPiece[]
  misfit: number
}

/** A stroke that patches are looked for, beside the other spots of the photo. */
export interface Stroke {
  radius: number
  points: readonly number[][]
  others: readonly RetouchSpot[]
}

/** What `crates/web` exports. */
interface Exports {
  memory: WebAssembly.Memory
  reserve: (bytes: number) => number
  begin: (width: number, height: number) => void
  part: (left: number, top: number, right: number, bottom: number) => number
  length: () => number
  areas: (width: number, height: number, left: number, top: number, right: number, bottom: number) => number
  draw: (left: number, top: number, right: number, bottom: number) => number
  changes: (width: number, height: number) => number
  look: (width: number, height: number, fullWidth: number, fullHeight: number) => number
  find: (radius: number) => number
  misfit: () => number
}

const NAMES = ['memory', 'reserve', 'begin', 'part', 'length', 'areas', 'draw', 'changes', 'look', 'find', 'misfit']

const isExports = (exports: object): exports is Exports => NAMES.every((name) => name in exports)

function exportsOf({ exports }: WebAssembly.Instance): Exports {
  if (!isExports(exports)) throw new Error('the module is of another version')
  return exports
}

const bounds = ({ left, top, width, height }: Rect) => [left, top, left + width, top + height] as const

/** Lays bytes where the module takes them from. */
function give(exports: Exports, bytes: Uint8Array | Uint8ClampedArray): void {
  const place = exports.reserve(bytes.length)
  // The memory is another one whenever it has grown.
  new Uint8Array(exports.memory.buffer).set(bytes, place)
}

/** The spots as numbers, in the order in which the module reads them. */
const told = (spots: readonly RetouchSpot[]): number[] => [
  spots.length,
  ...spots.flatMap(({ radius, copies, pieces }) => [
    radius,
    Number(copies ?? false),
    pieces.length,
    ...pieces.flatMap(({ from, points }) => [...from, points.length, ...points.flat()]),
  ]),
]

const inBytes = (numbers: readonly number[]) => new Uint8Array(Float64Array.from(numbers).buffer)

function answered({ memory, length }: Exports, place: number): DataView<ArrayBuffer> {
  if (place === 0) throw new Error('the spots do not belong to this photo')
  return new DataView(memory.buffer.slice(place, place + length()))
}

const AREA_BYTES = 16

function areaAt(answer: DataView, at: number): Rect {
  const [left, top, right, bottom] = [0, 4, 8, 12].map((offset) => answer.getUint32(at + offset, true))
  return { left, top, width: right - left, height: bottom - top }
}

const areasIn = (answer: DataView): Rect[] =>
  Array.from({ length: answer.byteLength / AREA_BYTES }, (_, index) => areaAt(answer, index * AREA_BYTES))

/** The parts of the photo that {@link draw} has to be given. */
export function areasFor(instance: WebAssembly.Instance, { spots, size, within }: Drawing): Rect[] {
  const exports = exportsOf(instance)
  give(exports, inBytes(told(spots)))
  return areasIn(answered(exports, exports.areas(size.width, size.height, ...bounds(within))))
}

/** Where a photo of `size` pixels looks different once it has other spots; some may overlap. */
export function changedAreas(
  instance: WebAssembly.Instance,
  size: Size,
  before: readonly RetouchSpot[],
  after: readonly RetouchSpot[],
): Rect[] {
  const exports = exportsOf(instance)
  give(exports, inBytes([...told(before), ...told(after)]))
  return areasIn(answered(exports, exports.changes(size.width, size.height)))
}

/** What the spots change of a photo, of which `parts` have what that takes. */
export function draw(instance: WebAssembly.Instance, { spots, size, within }: Drawing, parts: readonly Part[]): Part[] {
  const exports = exportsOf(instance)
  exports.begin(size.width, size.height)
  for (const { area, data } of parts) {
    give(exports, data)
    if (!exports.part(...bounds(area))) throw new Error('a part has not the pixels of its area')
  }
  give(exports, inBytes(told(spots)))
  const answer = answered(exports, exports.draw(...bounds(within)))
  const drawn: Part[] = []
  for (let at = 0; at < answer.byteLength;) {
    const area = areaAt(answer, at)
    const pixels = at + AREA_BYTES
    at = pixels + 4 * area.width * area.height
    drawn.push({ area, data: new Uint8ClampedArray(answer.buffer.slice(pixels, at)) })
  }
  return drawn
}

/** Takes a small copy of a photo of `full` pixels, in which patches are looked for from then on. */
export function lookIn(
  instance: WebAssembly.Instance,
  { data, width, height }: Pick<ImageData, 'data' | 'width' | 'height'>,
  full: Size,
): void {
  const exports = exportsOf(instance)
  give(exports, data)
  if (!exports.look(width, height, full.width, full.height)) throw new Error('the picture has not its pixels')
}

const NUMBER_BYTES = Float64Array.BYTES_PER_ELEMENT

/** Patches for a stroke, `undefined` when there is no room for any. */
export function findPatches(instance: WebAssembly.Instance, { radius, points, others }: Stroke): Found | undefined {
  const exports = exportsOf(instance)
  give(exports, inBytes([points.length, ...points.flat(), ...told(others)]))
  const place = exports.find(radius)
  if (place === 0) return undefined
  const answer = answered(exports, place)
  let at = 0
  const next = () => {
    const number = answer.getFloat64(at, true)
    at += NUMBER_BYTES
    return number
  }
  const [misfit, count] = [next(), next()]
  const pieces = Array.from({ length: count }, (): RetouchPiece => {
    const from = [next(), next()]
    return { points: Array.from({ length: next() }, () => [next(), next()]), from }
  })
  return { pieces, misfit }
}

/** How badly the patches of a spot fit, `undefined` when one shows what that or another spot hides. */
export function misfitOf(
  instance: WebAssembly.Instance,
  spot: RetouchSpot,
  others: readonly RetouchSpot[],
): number | undefined {
  const exports = exportsOf(instance)
  give(exports, inBytes(told([spot, ...others])))
  const misfit = exports.misfit()
  return misfit < 0 ? undefined : misfit
}
