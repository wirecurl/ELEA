import type { RetouchSpot } from '@/lib/api/schema.gen'
import { smallPicture } from '@/lib/color/painter'
import type { Size } from '@/lib/photo-edit'

import { Asking } from './answers'
import type { Found, Stroke } from './module'

/** Enough of a photo to look for patches in, which happens in a copy of 1024 pixels. */
const SEARCHED_PIXELS = 1_600_000

type Request =
  { picture: ImageData; full: Size } | { stroke: Stroke } | { spot: RetouchSpot; others: readonly RetouchSpot[] }

export type SearchRequest = Request & { id: number }

export type SearchAnswer = { id: number } & (
  { found: Found | undefined } | { misfit: number | undefined } | { failed: true }
)

const failed = () => new Error('no patches were looked for')

/** Looks for patches in one photo, in a worker of its own: a long stroke takes seconds, and drawing goes on meanwhile. */
export class PatchSearch {
  readonly #worker = new Asking<Request, SearchAnswer>(
    () => new Worker(new URL('./search.worker.ts', import.meta.url), { type: 'module' }),
  )
  readonly #image: HTMLImageElement
  readonly #full: Size
  #looks: Promise<SearchAnswer> | undefined

  constructor(image: HTMLImageElement, full: Size) {
    this.#image = image
    this.#full = full
  }

  /** The patches for a stroke, `undefined` when there is no room for any. */
  async find(stroke: Stroke): Promise<Found | undefined> {
    const answer = await this.#ask({ stroke })
    if ('found' in answer) return answer.found
    throw failed()
  }

  /** How badly a spot fits as it is, `undefined` when one of its patches shows what that or another spot hides. */
  async misfit(spot: RetouchSpot, others: readonly RetouchSpot[]): Promise<number | undefined> {
    const answer = await this.#ask({ spot, others })
    if ('misfit' in answer) return answer.misfit
    throw failed()
  }

  /** What was asked for is never answered. */
  end(): void {
    this.#worker.end()
    this.#looks = undefined
  }

  /** What failed is tried again with the photo, which another worker does not know. */
  async #ask(request: Request): Promise<SearchAnswer> {
    this.#looks ??= this.#look()
    try {
      const looked = await this.#looks
      if ('failed' in looked) throw failed()
      return await this.#worker.ask(request)
    } catch (error) {
      this.#looks = undefined
      throw error
    }
  }

  async #look(): Promise<SearchAnswer> {
    const picture = smallPicture(this.#image, SEARCHED_PIXELS)
    if (!picture) throw failed()
    return this.#worker.ask({ picture, full: this.#full }, [picture.data.buffer])
  }
}
