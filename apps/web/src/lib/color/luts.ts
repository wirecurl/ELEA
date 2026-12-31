import type { SensorLight } from '@/lib/relight/light'

import type { Cells } from './grid'
import type { Lut } from './lut'
import type { Space } from './space'
import type { Colours } from './tables'

export interface LutRequest {
  id: number
  colours: Colours
  size: number
  /** What the photo is drawn from, which tells how finely its masks are drawn. */
  photo: Cells
  /** What its numbers mean. */
  space: Space
  /** What the camera made of the light of the sensor, where that is at hand. */
  rendering?: object
}

export interface LutAnswer {
  id: number
  lut: Lut | undefined
}

/**
 * `live` is for what the user moves right now, `rest` for the same as finely as it is drawn in the end, and `previews`
 * for the many small ones, so that none of them ever holds up another kind.
 */
export type Lane = 'live' | 'rest' | 'previews'

const workers = new Map<Lane, Worker>()
const waiting = new Map<number, (lut: Lut | undefined) => void>()
let nextId = 0

function workerOf(lane: Lane): Worker {
  const running = workers.get(lane)
  if (running) return running
  const worker = new Worker(new URL('./lut.worker.ts', import.meta.url), { type: 'module' })
  worker.addEventListener('message', ({ data: { id, lut } }: MessageEvent<LutAnswer>) => {
    waiting.get(id)?.(lut)
    waiting.delete(id)
  })
  workers.set(lane, worker)
  return worker
}

/**
 * The table of light and colour of a photo in `photo` pixels with numbers of `space`; `undefined` when their look is
 * unknown here or its table cannot be loaded. Without its `light` an edit that starts from that is only nearly right.
 */
export function requestLut(
  colours: Colours,
  size: number,
  photo: Cells,
  space: Space,
  lane: Lane,
  light?: SensorLight,
): Promise<Lut | undefined> {
  const id = nextId++
  const request: LutRequest = {
    id,
    colours: { adjustments: colours.adjustments, masks: colours.masks, raw: colours.raw },
    size,
    photo: { width: photo.width, height: photo.height },
    space,
    rendering: colours.raw ? light?.rendering : undefined,
  }
  return new Promise((resolve) => {
    waiting.set(id, (lut) => {
      const isRelit = lut?.relight || lut?.masks?.layers.some(({ relight }) => relight)
      resolve(lut && isRelit ? { ...lut, light: light?.picture } : lut)
    })
    workerOf(lane).postMessage(request)
  })
}
