import { brightnessMap } from '@/lib/color/brightness'
import { detailMap } from '@/lib/color/detail'
import { grainOf } from '@/lib/color/grain'
import type { GrainAnswer, GrainRequest } from '@/lib/color/grains'
import type { LutAnswer, LutRequest } from '@/lib/color/luts'
import type { MapAnswer, MapRequest } from '@/lib/color/photo-maps'
import { subjectMap } from '@/lib/color/subject'
import { tableMaker } from '@/lib/color/tables'
import { tintMap } from '@/lib/color/tint'
import { thumbhashBlobUrl } from '@/lib/thumbhash'

type Request = { id: number; hashes: string[] } | LutRequest | MapRequest | GrainRequest

/** Stands in for the workers, answering on the next task as they would. */
export class InlineWorker extends EventTarget {
  postMessage(request: Request) {
    setTimeout(() => {
      const data = answerTo(request)
      this.dispatchEvent(new MessageEvent('message', { data }))
    })
  }
}

function answerTo(request: Request) {
  if ('hashes' in request) return thumbhashes(request)
  if ('shape' in request) return grain(request)
  return 'picture' in request ? map(request) : lut(request)
}

const thumbhashes = ({ id, hashes }: { id: number; hashes: string[] }) => ({ id, urls: hashes.map(thumbhashBlobUrl) })

/** Imported looks have no table here. */
const lut = ({ id, colours, photo, space }: LutRequest): LutAnswer => ({
  id,
  lut: tableMaker()(colours, 2, photo, space),
})

const map = ({ id, kind, picture }: MapRequest): MapAnswer => ({ id, maps: mapsOf(kind, picture) })

function mapsOf(kind: MapRequest['kind'], picture: MapRequest['picture']): MapAnswer['maps'] {
  if (typeof kind === 'object') return { subject: subjectMap(picture, kind) }
  if (kind === 'detail') return { detail: detailMap(picture) }
  return kind === 'brightness' ? { brightness: brightnessMap(picture) } : { tints: tintMap(picture) }
}

const grain = ({ id, shape }: GrainRequest): GrainAnswer => ({ id, moves: grainOf(shape, shape, shape.whole) })
