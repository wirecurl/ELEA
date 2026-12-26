import { brightnessMap } from './brightness'
import { detailMap } from './detail'
import type { MapAnswer, MapRequest } from './photo-maps'

addEventListener('message', ({ data: { id, kind, picture } }: MessageEvent<MapRequest>) => {
  if (kind === 'detail') {
    const detail = detailMap(picture)
    const answer: MapAnswer = { id, maps: { detail } }
    postMessage(answer, { transfer: [detail.cells.buffer, detail.fine.cells.buffer] })
  } else {
    const brightness = brightnessMap(picture)
    const answer: MapAnswer = { id, maps: { brightness } }
    postMessage(answer, { transfer: [brightness.cells.buffer] })
  }
})
