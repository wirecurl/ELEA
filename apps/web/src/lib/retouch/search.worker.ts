import instantiate from './elea_web.wasm?init'
import { findPatches, lookIn, misfitOf } from './module'
import type { SearchAnswer, SearchRequest } from './search'

const loading = instantiate()

function answerTo(instance: WebAssembly.Instance, request: SearchRequest): SearchAnswer {
  const { id } = request
  if ('stroke' in request) return { id, found: findPatches(instance, request.stroke) }
  if ('spot' in request) return { id, misfit: misfitOf(instance, request.spot, request.others) }
  lookIn(instance, request.picture, request.full)
  return { id, found: undefined }
}

addEventListener('message', async ({ data }: MessageEvent<SearchRequest>) => {
  const answer = await loading
    .then((instance) => answerTo(instance, data))
    // What a promise throws here would reach nobody.
    .catch((): SearchAnswer => ({ id: data.id, failed: true }))
  postMessage(answer)
})
