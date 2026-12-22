import { thumbhashBlobUrl } from '@/lib/thumbhash'

/** Stands in for the thumbhash worker, answering on the next task as a worker would. */
export class InlineWorker extends EventTarget {
  postMessage({ id, hashes }: { id: number; hashes: string[] }) {
    setTimeout(() => {
      const urls = hashes.map(thumbhashBlobUrl)
      this.dispatchEvent(new MessageEvent('message', { data: { id, urls } }))
    })
  }
}
