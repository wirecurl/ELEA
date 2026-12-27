import type { Draft, Level } from '@/lib/photo-edit'

/** A photo as it lies: what tilts it counts once it is mirrored and turned. */
export type Lies = Pick<Draft, 'mirrored' | 'quarterTurns'>

export interface LevelRequest extends Lies {
  picture: Pick<ImageData, 'data' | 'width' | 'height'>
}

/** What `crates/web` exports. */
interface Exports {
  memory: WebAssembly.Memory
  reserve: (bytes: number) => number
  level: (width: number, height: number, mirrored: number, quarterTurns: number) => number
}

const isExports = (exports: object): exports is Exports =>
  'memory' in exports && 'reserve' in exports && 'level' in exports

/** How the photo in `picture` has to be straightened and tilted, by the lines in it; `undefined` when none tells. */
export function levelIn({ exports }: WebAssembly.Instance, request: LevelRequest): Level | undefined {
  if (!isExports(exports)) throw new Error('the module is of another version')
  const { data, width, height } = request.picture
  const place = exports.reserve(data.length)
  // The memory is another one whenever it has grown.
  new Uint8Array(exports.memory.buffer).set(data, place)
  const found = exports.level(width, height, Number(request.mirrored), request.quarterTurns)
  if (found === 0) return undefined
  const [straighten = 0, vertical = 0, horizontal = 0] = new Float64Array(exports.memory.buffer, found, 3)
  return { straighten, vertical, horizontal }
}
