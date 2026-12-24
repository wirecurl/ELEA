import { develop } from '@/lib/color/develop'
import { evenOf } from '@/lib/color/even'
import { sample } from '@/lib/color/lut'
import type { LutAnswer, LutRequest } from '@/lib/color/luts'
import { thumbhashBlobUrl } from '@/lib/thumbhash'

type Request = { id: number; hashes: string[] } | LutRequest

/** Stands in for the workers, answering on the next task as they would. */
export class InlineWorker extends EventTarget {
  postMessage(request: Request) {
    setTimeout(() => {
      const data = 'hashes' in request ? thumbhashes(request) : lut(request)
      this.dispatchEvent(new MessageEvent('message', { data }))
    })
  }
}

const thumbhashes = ({ id, hashes }: { id: number; hashes: string[] }) => ({ id, urls: hashes.map(thumbhashBlobUrl) })

/** Imported looks have no table here. */
function lut({ id, adjustments }: LutRequest): LutAnswer {
  const pixel = develop(adjustments)
  return { id, lut: pixel && { ...sample(pixel, 2), even: evenOf(adjustments) } }
}
