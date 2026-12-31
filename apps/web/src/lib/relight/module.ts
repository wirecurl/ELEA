import type { Table } from '@/lib/color/lut'
import { SHAPER } from '@/lib/color/lut'
import type { Space } from '@/lib/color/space'
import type { Adjustments } from '@/lib/api/schema.gen'

/** What `crates/web` exports. */
interface Exports {
  memory: WebAssembly.Memory
  reserve: (bytes: number) => number
  relight: (size: number, wide: boolean) => number
}

const isExports = (exports: object): exports is Exports =>
  'memory' in exports && 'reserve' in exports && 'relight' in exports

/** What of settings changes the light itself. */
export type OtherLight = Pick<Adjustments, 'temperature' | 'tint' | 'exposure'>

/**
 * From the coded light of the sensor to what settings that ask for other light multiply each channel of a photo in
 * `space` by, with `size` samples along each side. `rendering` is what the server says of the photo.
 */
export function relightTable(
  { exports }: WebAssembly.Instance,
  rendering: object,
  { temperature = 0, tint = 0, exposure = 0 }: OtherLight,
  space: Space,
  size: number,
): Table {
  if (!isExports(exports)) throw new Error('the module is of another version')
  const wanted = new TextEncoder().encode(JSON.stringify({ rendering, adjustments: { temperature, tint, exposure } }))
  const given = exports.reserve(wanted.length)
  // The memory is another one whenever it has grown.
  new Uint8Array(exports.memory.buffer).set(wanted, given)
  const made = exports.relight(size, space === 'display-p3')
  if (made === 0) throw new Error('the photo gets no other light')
  const places = SHAPER + 1
  const numbers = new Float32Array(exports.memory.buffer.slice(made, made + 4 * (places + 3 * size ** 3)))
  return { size, shaper: numbers.slice(0, places), values: numbers.slice(places) }
}
