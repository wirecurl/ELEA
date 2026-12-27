import type { Rect } from '@/lib/photo-edit'

import type { Drawing, Part } from './module'

export interface RetouchRequest {
  id: number
  drawing: Drawing
  /** Of the photo; without them the answer is which areas they have to be of. */
  parts?: readonly Part[]
}

export type RetouchAnswer = { id: number } & ({ areas: Rect[] } | { parts: Part[] } | { failed: true })

interface Waiting {
  resolve: (answer: RetouchAnswer) => void
  reject: (error: Error) => void
}

let worker: Worker | undefined
let nextId = 0
const waiting = new Map<number, Waiting>()

function start(): Worker {
  const started = new Worker(new URL('./retouch.worker.ts', import.meta.url), { type: 'module' })
  started.addEventListener('message', ({ data }: MessageEvent<RetouchAnswer>) => {
    waiting.get(data.id)?.resolve(data)
    waiting.delete(data.id)
  })
  // Without its script, as when the network is gone. The next photo has it tried again.
  started.addEventListener('error', ({ message }) => {
    worker = undefined
    for (const { reject } of waiting.values()) reject(new Error(message))
    waiting.clear()
  })
  return started
}

function ask(drawing: Drawing, parts?: readonly Part[]): Promise<RetouchAnswer> {
  worker ??= start()
  const [id, asked] = [nextId++, worker]
  return new Promise((resolve, reject) => {
    waiting.set(id, { resolve, reject })
    const request: RetouchRequest = { id, drawing, parts }
    asked.postMessage(request, parts?.map(({ data }) => data.buffer) ?? [])
  })
}

/** What spots change of a photo, of which `read` gives what that takes; its pixels are gone afterwards. */
export async function requestSpots(drawing: Drawing, read: (area: Rect) => Part): Promise<Part[]> {
  const needed = await ask(drawing)
  const drawn = 'areas' in needed ? await ask(drawing, needed.areas.map(read)) : needed
  if ('parts' in drawn) return drawn.parts
  throw new Error('the spots were not drawn')
}
