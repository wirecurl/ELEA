import instantiate from '@/lib/relight/elea_web.wasm?init'
import { relightTable } from '@/lib/relight/module'

import { type Cube, readCube } from './cube'
import type { LutAnswer, LutRequest } from './luts'
import type { Space } from './space'
import { type Relighter, tableMaker } from './tables'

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

let loading: Promise<WebAssembly.Instance> | undefined

/** Nothing when its module cannot be loaded, which is tried again with the next table. */
async function relighterFor(rendering: object, space: Space): Promise<Relighter | undefined> {
  loading ??= instantiate()
  try {
    const instance = await loading
    return { rendering, table: (settings, size) => relightTable(instance, rendering, settings, space, size) }
  } catch {
    loading = undefined
    return undefined
  }
}

const make = tableMaker()

addEventListener('message', async ({ data }: MessageEvent<LutRequest>) => {
  const { id, colours, size, photo, space, rendering } = data
  const hash = colours.adjustments?.look?.lut
  const [look, relighter] = await Promise.all([
    hash === undefined ? undefined : importedLook(hash),
    rendering && relighterFor(rendering, space),
  ])
  const lut = make(colours, size, photo, space, look, relighter)
  const answer: LutAnswer = { id, lut }
  postMessage(answer)
})
