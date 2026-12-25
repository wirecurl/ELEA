import { detailMap } from './detail'
import type { DetailAnswer, DetailRequest } from './detail-maps'

addEventListener('message', ({ data: { id, picture } }: MessageEvent<DetailRequest>) => {
  const map = detailMap(picture)
  const answer: DetailAnswer = { id, map }
  postMessage(answer, { transfer: [map.cells.buffer, map.fine.cells.buffer] })
})
