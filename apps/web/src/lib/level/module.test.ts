// @vitest-environment node
import { beforeAll, describe, expect, it } from 'vitest'

// `mise run web:module` builds it.
import instantiate from './elea_web.wasm?init'
import { levelIn, type LevelRequest } from './module'

const [WIDTH, HEIGHT] = [800, 600]

/** Upright bars as a camera sees them that looks up and is turned a little. */
function bars(): LevelRequest['picture'] {
  const half = Math.hypot(WIDTH, HEIGHT) / 2
  const data = Uint8ClampedArray.from({ length: WIDTH * HEIGHT * 4 }, (_, index) => {
    if (index % 4 === 3) return 255
    const pixel = Math.floor(index / 4)
    const across = ((pixel % WIDTH) - WIDTH / 2) / half
    const down = (Math.floor(pixel / WIDTH) - HEIGHT / 2) / half
    const bar = ((across + 0.03 * down) / (1 + 0.15 * down)) * 8
    return bar - Math.floor(bar) < 0.5 ? 200 : 60
  })
  return { data, width: WIDTH, height: HEIGHT }
}

describe('the module of crates/web', () => {
  let instance: WebAssembly.Instance
  beforeAll(async () => {
    instance = await instantiate()
  })

  it('tells how a photo has to be straightened and tilted, as it is mirrored', () => {
    const found = levelIn(instance, { picture: bars(), mirrored: false, quarterTurns: 0 })
    const mirrored = levelIn(instance, { picture: bars(), mirrored: true, quarterTurns: 0 })
    if (!found || !mirrored) throw new Error('nothing found')
    expect(Math.abs(found.straighten)).toBeGreaterThan(0.5)
    expect(Math.abs(found.vertical)).toBeGreaterThan(5)
    expect(mirrored.straighten).toBeCloseTo(-found.straighten, 0)
    expect(mirrored.vertical).toBeCloseTo(found.vertical, -1)
  })

  it('finds nothing in a plain photo, however large, nor in one that is not whole', () => {
    const request = { mirrored: false, quarterTurns: 0 }
    const plain = { data: new Uint8ClampedArray(1600 * 1200 * 4), width: 1600, height: 1200 }
    expect(levelIn(instance, { ...request, picture: plain })).toBeUndefined()
    expect(levelIn(instance, { ...request, picture: { ...plain, data: plain.data.slice(0, 8) } })).toBeUndefined()
  })
})
