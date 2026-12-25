import { develop } from '@/lib/color/develop'
import { detailMap } from '@/lib/color/detail'
import type { DetailAnswer, DetailRequest } from '@/lib/color/detail-maps'
import { grainOf } from '@/lib/color/grain'
import type { GrainAnswer, GrainRequest } from '@/lib/color/grains'
import { localOf } from '@/lib/color/local'
import { sample } from '@/lib/color/lut'
import type { LutAnswer, LutRequest } from '@/lib/color/luts'
import { thumbhashBlobUrl } from '@/lib/thumbhash'

type Request = { id: number; hashes: string[] } | LutRequest | DetailRequest | GrainRequest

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
  return 'picture' in request ? detail(request) : lut(request)
}

const thumbhashes = ({ id, hashes }: { id: number; hashes: string[] }) => ({ id, urls: hashes.map(thumbhashBlobUrl) })

/** Imported looks have no table here. */
function lut({ id, adjustments }: LutRequest): LutAnswer {
  const pixel = develop(adjustments)
  return { id, lut: pixel && { ...sample(pixel, 2), local: localOf(adjustments) } }
}

const detail = ({ id, picture }: DetailRequest): DetailAnswer => ({ id, map: detailMap(picture) })

const grain = ({ id, shape }: GrainRequest): GrainAnswer => ({ id, moves: grainOf(shape, shape.width, shape.height) })
