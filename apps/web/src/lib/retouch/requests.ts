import type { RedEye, RetouchSpot } from '@/lib/api/schema.gen'
import type { Rect, Size } from '@/lib/photo-edit'

import { Asking } from './answers'
import type { Aim, Drawing, FoundEye, Part } from './module'

type Request =
  /** Of the photo `parts` are; without them the answer is which areas they have to be of. */
  | { drawing: Drawing; parts?: readonly Part[] }
  | { size: Size; before: readonly RetouchSpot[]; after: readonly RetouchSpot[] }
  /** Without a `part` of the photo the answer is which area it has to be of. */
  | { aim: Aim; part?: Part }
  | { eyes: readonly RedEye[]; of: Size; parts: readonly Part[] }

export type RetouchRequest = Request & { id: number }

export type RetouchAnswer = { id: number } & (
  { areas: Rect[] } | { parts: Part[] } | { found: FoundEye } | { failed: true }
)

const worker = new Asking<Request, RetouchAnswer>(
  () => new Worker(new URL('./retouch.worker.ts', import.meta.url), { type: 'module' }),
)

const failed = () => new Error('the spots were not drawn')

/** What spots change of a photo, of which `read` gives what that takes; its pixels are gone afterwards. */
export async function requestSpots(drawing: Drawing, read: (area: Rect) => Part): Promise<Part[]> {
  const needed = await worker.ask({ drawing })
  if (!('areas' in needed)) throw failed()
  const parts = needed.areas.map(read)
  const drawn = await worker.ask(
    { drawing, parts },
    parts.map(({ data }) => data.buffer),
  )
  if ('parts' in drawn) return drawn.parts
  throw failed()
}

/** Where a photo of `size` pixels looks different once it has the spots `after` instead of `before`. */
export async function requestChanges(
  size: Size,
  before: readonly RetouchSpot[],
  after: readonly RetouchSpot[],
): Promise<Rect[]> {
  const answer = await worker.ask({ size, before, after })
  if ('areas' in answer) return answer.areas
  throw failed()
}

const notFound = () => new Error('no eye was looked for')

/** The red pupil closest to where one points at, if there is any, in a picture of which `read` gives what that takes. */
export async function requestEye(aim: Aim, read: (area: Rect) => Part): Promise<FoundEye> {
  const needed = await worker.ask({ aim })
  if (!('areas' in needed)) throw notFound()
  const part = read(needed.areas[0])
  const answer = await worker.ask({ aim, part }, [part.data.buffer])
  if ('found' in answer) return answer.found
  throw notFound()
}

/** Parts of a photo of `size` pixels with these eyes darkened; their pixels are gone afterwards. */
export async function requestDarkened(eyes: readonly RedEye[], size: Size, parts: readonly Part[]): Promise<Part[]> {
  const answer = await worker.ask(
    { eyes, of: size, parts },
    parts.map(({ data }) => data.buffer),
  )
  if ('parts' in answer) return answer.parts
  throw new Error('the eyes were not drawn')
}
