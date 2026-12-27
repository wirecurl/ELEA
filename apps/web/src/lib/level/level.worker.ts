import instantiate from './elea_web.wasm?init'
import type { LevelAnswer } from './level'
import { levelIn, type LevelRequest } from './module'

addEventListener('message', async ({ data }: MessageEvent<LevelRequest>) => {
  const answer: LevelAnswer = await instantiate().then(
    (instance) => ({ level: levelIn(instance, data) }),
    // What a promise throws here would reach nobody.
    () => 'failed' as const,
  )
  postMessage(answer)
})
