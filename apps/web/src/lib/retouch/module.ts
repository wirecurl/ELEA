import type { RetouchSpot } from '@/lib/api/schema.gen'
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

/** What `crates/web` exports. */
interface Exports {
  memory: WebAssembly.Memory
  reserve: (bytes: number) => number
  begin: (width: number, height: number) => void
  part: (left: number, top: number, right: number, bottom: number) => number
  length: () => number
  areas: (width: number, height: number, left: number, top: number, right: number, bottom: number) => number
  draw: (left: number, top: number, right: number, bottom: number) => number
}

const isExports = (exports: object): exports is Exports =>
  ['memory', 'reserve', 'begin', 'part', 'length', 'areas', 'draw'].every((name) => name in exports)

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
function told(spots: readonly RetouchSpot[]): Uint8Array {
  const numbers = spots.flatMap(({ radius, copies, pieces }) => [
    radius,
    Number(copies ?? false),
    pieces.length,
    ...pieces.flatMap(({ from, points }) => [...from, points.length, ...points.flat()]),
  ])
  return new Uint8Array(Float64Array.of(spots.length, ...numbers).buffer)
}

function answered({ memory, length }: Exports, place: number): DataView<ArrayBuffer> {
  if (place === 0) throw new Error('the spots do not belong to this photo')
  return new DataView(memory.buffer.slice(place, place + length()))
}

const AREA_BYTES = 16

function areaAt(answer: DataView, at: number): Rect {
  const [left, top, right, bottom] = [0, 4, 8, 12].map((offset) => answer.getUint32(at + offset, true))
  return { left, top, width: right - left, height: bottom - top }
}

/** The parts of the photo that {@link draw} has to be given. */
export function areasFor(instance: WebAssembly.Instance, { spots, size, within }: Drawing): Rect[] {
  const exports = exportsOf(instance)
  give(exports, told(spots))
  const answer = answered(exports, exports.areas(size.width, size.height, ...bounds(within)))
  return Array.from({ length: answer.byteLength / AREA_BYTES }, (_, index) => areaAt(answer, index * AREA_BYTES))
}

/** What the spots change of a photo, of which `parts` have what that takes. */
export function draw(instance: WebAssembly.Instance, { spots, size, within }: Drawing, parts: readonly Part[]): Part[] {
  const exports = exportsOf(instance)
  exports.begin(size.width, size.height)
  for (const { area, data } of parts) {
    give(exports, data)
    if (!exports.part(...bounds(area))) throw new Error('a part has not the pixels of its area')
  }
  give(exports, told(spots))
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
