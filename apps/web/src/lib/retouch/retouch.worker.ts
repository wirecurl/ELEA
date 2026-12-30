import instantiate from './elea_web.wasm?init'
import { areaAround, areasFor, changedAreas, darken, draw, findEye } from './module'
import type { RetouchAnswer, RetouchRequest } from './requests'

const loading = instantiate()

function answerTo(instance: WebAssembly.Instance, request: RetouchRequest): RetouchAnswer {
  const { id } = request
  if ('size' in request) return { id, areas: changedAreas(instance, request.size, request.before, request.after) }
  if ('eyes' in request) return { id, parts: darken(instance, request.eyes, request.of, request.parts) }
  if ('aim' in request) {
    const { aim, part } = request
    return part ? { id, found: findEye(instance, aim, part) } : { id, areas: [areaAround(instance, aim)] }
  }
  const { drawing, parts } = request
  return parts ? { id, parts: draw(instance, drawing, parts) } : { id, areas: areasFor(instance, drawing) }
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
