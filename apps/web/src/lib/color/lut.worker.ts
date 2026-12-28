import { type Cube, readCube } from './cube'
import type { LutAnswer, LutRequest } from './luts'
import { tableMaker } from './tables'

const imported = new Map<string, Promise<Cube | undefined>>()

/** The table of an imported look, kept once it was loaded. */
function importedLook(hash: string): Promise<Cube | undefined> {
  const known = imported.get(hash)
  if (known) return known
  const loaded = fetch(`/api/luts/${encodeURIComponent(hash)}`)
    .then(async (response) => (response.ok ? readCube(await response.arrayBuffer()) : undefined))
    .catch(() => undefined)
    .then((cube) => {
      if (!cube) imported.delete(hash)
      return cube
    })
  imported.set(hash, loaded)
  return loaded
}

const make = tableMaker()

addEventListener('message', async ({ data: { id, colours, size, photo, space } }: MessageEvent<LutRequest>) => {
  const hash = colours.adjustments?.look?.lut
  const lut = make(colours, size, photo, space, hash === undefined ? undefined : await importedLook(hash))
  const answer: LutAnswer = { id, lut }
  postMessage(answer)
})
