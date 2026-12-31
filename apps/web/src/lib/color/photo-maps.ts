import type { BrightnessMap } from './brightness'
import type { DetailMap } from './detail'
import type { Pixels } from './grid'
import type { Subject, SubjectMap } from './subject'
import type { TintMap } from './tint'

/** The maps of a photo that take too long to be made while the user waits. */
export interface PhotoMaps {
  detail: DetailMap
  brightness: BrightnessMap
  tints: TintMap
}
export type MapKind = keyof PhotoMaps

export interface MapRequest {
  id: number
  /** Which one, or what it is to be made of. */
  kind: MapKind | Subject
  picture: Pixels
}

export interface MapAnswer {
  id: number
  /** The one that was asked for. */
  maps: Partial<PhotoMaps & { subject: SubjectMap }>
}

let worker: Worker | undefined
let nextId = 0
const waiting = new Map<number, (maps: MapAnswer['maps']) => void>()

/** Makes a map of a picture, whose pixels are gone afterwards, without holding up the page. */
export function requestMap(
  kind: MapRequest['kind'],
  { data, width, height, colorSpace }: ImageData,
): Promise<MapAnswer['maps']> {
  if (!worker) {
    worker = new Worker(new URL('./photo-maps.worker.ts', import.meta.url), { type: 'module' })
    worker.addEventListener('message', ({ data: { id, maps } }: MessageEvent<MapAnswer>) => {
      waiting.get(id)?.(maps)
      waiting.delete(id)
    })
  }
  const request: MapRequest = { id: nextId++, kind, picture: { data, width, height, colorSpace } }
  const sent = worker
  return new Promise((resolve) => {
    waiting.set(request.id, resolve)
    sent.postMessage(request, [data.buffer])
  })
}
