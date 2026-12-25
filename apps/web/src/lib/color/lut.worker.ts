import { type Cube, readCube } from './cube'
import { develop } from './develop'
import { localOf } from './local'
import { sample } from './lut'
import type { LutAnswer, LutRequest } from './luts'

const tables = new Map<string, Promise<Cube | undefined>>()

/** The table of an imported look, kept once it was loaded. */
function tableOf(hash: string): Promise<Cube | undefined> {
  const known = tables.get(hash)
  if (known) return known
  const loaded = fetch(`/api/luts/${encodeURIComponent(hash)}`)
    .then(async (response) => (response.ok ? readCube(await response.arrayBuffer()) : undefined))
    .catch(() => undefined)
    .then((cube) => {
      if (!cube) tables.delete(hash)
      return cube
    })
  tables.set(hash, loaded)
  return loaded
}

addEventListener('message', async ({ data: { id, adjustments, size } }: MessageEvent<LutRequest>) => {
  const hash = adjustments.look?.lut
  const pixel = develop(adjustments, hash === undefined ? undefined : await tableOf(hash))
  const lut = pixel && { ...sample(pixel, size), local: localOf(adjustments) }
  const answer: LutAnswer = { id, lut }
  postMessage(answer, { transfer: lut ? [lut.shaper.buffer, lut.values.buffer] : [] })
})
