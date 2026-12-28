import instantiate from './elea_web.wasm?init'
import { drawDetail } from './module'
import type { DetailAnswer, DetailRequest } from './requests'

const loading = instantiate()

addEventListener('message', async ({ data: { id, ...drawing } }: MessageEvent<DetailRequest>) => {
  const answer = await loading
    .then((instance): DetailAnswer => ({ id, data: drawDetail(instance, drawing) }))
    // What a promise throws here would reach nobody.
    .catch((): DetailAnswer => ({ id, failed: true }))
  postMessage(answer, { transfer: 'data' in answer ? [answer.data.buffer] : [] })
})
