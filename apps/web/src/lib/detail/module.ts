import type { Pixels } from '@/lib/color/grid'

/** How much noise goes and how sharp a photo gets. What the numbers mean is defined in the crate `elea-detail`. */
export interface Amounts {
  sharpness: number
  radius: number
  protection: number
  noise: number
  colorNoise: number
}

/** The RGBA pixels of a picture that is `scale` times as large as its file. */
export interface Drawing extends Amounts {
  picture: Pixels
  scale: number
}

/** What `crates/web` exports. */
interface Exports {
  memory: WebAssembly.Memory
  reserve: (bytes: number) => number
  detail: (
    width: number,
    scale: number,
    sharpness: number,
    radius: number,
    protection: number,
    noise: number,
    colorNoise: number,
  ) => number
}

const isExports = (exports: object): exports is Exports =>
  'memory' in exports && 'reserve' in exports && 'detail' in exports

/** The pixels of a picture with less noise and sharper, all of them opaque. */
export function drawDetail({ exports }: WebAssembly.Instance, drawing: Drawing): Uint8ClampedArray<ArrayBuffer> {
  if (!isExports(exports)) throw new Error('the module is of another version')
  const { picture, scale, sharpness, radius, protection, noise, colorNoise } = drawing
  const { data, width } = picture
  const given = exports.reserve(data.length)
  // The memory is another one whenever it has grown.
  new Uint8Array(exports.memory.buffer).set(data, given)
  const drawn = exports.detail(width, scale, sharpness, radius, protection, noise, colorNoise)
  if (drawn === 0) throw new Error('the picture has not its pixels')
  return new Uint8ClampedArray(exports.memory.buffer.slice(drawn, drawn + data.length))
}
