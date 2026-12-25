import type { DetailMap } from './detail'

export interface DetailRequest {
  id: number
  picture: Pick<ImageData, 'data' | 'width' | 'height'>
}

export interface DetailAnswer {
  id: number
  map: DetailMap
}

let worker: Worker | undefined
let nextId = 0
const waiting = new Map<number, (map: DetailMap) => void>()

/** Makes the map of a picture, whose pixels are gone afterwards, without holding up the page. */
export function requestDetailMap({ data, width, height }: ImageData): Promise<DetailMap> {
  if (!worker) {
    worker = new Worker(new URL('./detail-maps.worker.ts', import.meta.url), { type: 'module' })
    worker.addEventListener('message', ({ data: { id, map } }: MessageEvent<DetailAnswer>) => {
      waiting.get(id)?.(map)
      waiting.delete(id)
    })
  }
  const request: DetailRequest = { id: nextId++, picture: { data, width, height } }
  const sent = worker
  return new Promise((resolve) => {
    waiting.set(request.id, resolve)
    sent.postMessage(request, [data.buffer])
  })
}
