import instantiate from './elea_web.wasm?init'
import { areasFor, draw } from './module'
import type { RetouchAnswer, RetouchRequest } from './requests'

const loading = instantiate()

function answerTo(instance: WebAssembly.Instance, { id, drawing, parts }: RetouchRequest): RetouchAnswer {
  if (!parts) return { id, areas: areasFor(instance, drawing) }
  return { id, parts: draw(instance, drawing, parts) }
}

addEventListener('message', async ({ data }: MessageEvent<RetouchRequest>) => {
  const answer = await loading
    .then((instance) => answerTo(instance, data))
    // What a promise throws here would reach nobody.
    .catch((): RetouchAnswer => ({ id: data.id, failed: true }))
  postMessage(answer, {
    transfer: 'parts' in answer ? answer.parts.map((part) => part.data.buffer) : [],
  })
})
