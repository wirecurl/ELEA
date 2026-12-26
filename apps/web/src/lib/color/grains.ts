import type { Grain } from '@/lib/api/schema.gen'

import type { Cells, Values, Whole } from './grid'

/** What the grain of a picture is but for how strong it is. */
export interface GrainShape extends Pick<Grain, 'size' | 'roughness'>, Cells {
  /** What the picture is a part of. */
  whole: Whole
}

export interface GrainRequest {
  id: number
  shape: GrainShape
}

export interface GrainAnswer {
  id: number
  moves: Values
}

let worker: Worker | undefined
let nextId = 0
const waiting = new Map<number, (moves: Values) => void>()

/** Finds the grain of a picture, as `grainOf` does, without holding up the page. */
export function requestGrain(shape: GrainShape): Promise<Values> {
  if (!worker) {
    worker = new Worker(new URL('./grains.worker.ts', import.meta.url), { type: 'module' })
    worker.addEventListener('message', ({ data: { id, moves } }: MessageEvent<GrainAnswer>) => {
      waiting.get(id)?.(moves)
      waiting.delete(id)
    })
  }
  const request: GrainRequest = { id: nextId++, shape }
  const sent = worker
  return new Promise((resolve) => {
    waiting.set(request.id, resolve)
    sent.postMessage(request)
  })
}
