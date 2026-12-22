import { thumbhashBlobUrl } from './thumbhash'

addEventListener('message', (event: MessageEvent<{ id: number; hashes: string[] }>) => {
  postMessage({ id: event.data.id, urls: event.data.hashes.map(thumbhashBlobUrl) })
})
