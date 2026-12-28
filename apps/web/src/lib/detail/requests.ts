import { Asking } from '@/lib/retouch/answers'

import type { Drawing } from './module'

export type DetailRequest = Drawing & { id: number }

export type DetailAnswer = { id: number } & ({ data: Uint8ClampedArray<ArrayBuffer> } | { failed: true })

/** So many pictures are drawn at once, if the device has as many cores beside that of the page. */
const MOST_WORKERS = 4

const workers = Array.from({ length: Math.min(Math.max(navigator.hardwareConcurrency - 1, 1), MOST_WORKERS) }, () => ({
  drawer: new Asking<Drawing, DetailAnswer>(
    () => new Worker(new URL('./detail.worker.ts', import.meta.url), { type: 'module' }),
  ),
  waiting: 0,
}))

/** The pixels of a picture with less noise and sharper. Its own are gone afterwards. */
export async function requestDetail(drawing: Drawing): Promise<Uint8ClampedArray<ArrayBuffer>> {
  // The first of those with the least to do, so that no more are started than are needed.
  const worker = workers.reduce((least, each) => (each.waiting < least.waiting ? each : least))
  worker.waiting += 1
  try {
    const answer = await worker.drawer.ask(drawing, [drawing.picture.data.buffer])
    if ('data' in answer) return answer.data
    throw new Error('the picture was not drawn')
  } finally {
    worker.waiting -= 1
  }
}
