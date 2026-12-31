import { brightnessMap } from './brightness'
import { detailMap } from './detail'
import type { MapAnswer, MapRequest } from './photo-maps'
import { subjectMap } from './subject'
import { tintMap } from './tint'

addEventListener('message', ({ data: { id, kind, picture } }: MessageEvent<MapRequest>) => {
  const send = (maps: MapAnswer['maps'], ...transfer: ArrayBuffer[]) => {
    const answer: MapAnswer = { id, maps }
    postMessage(answer, { transfer })
  }
  if (typeof kind === 'object') {
    const subject = subjectMap(picture, kind)
    send({ subject }, subject.cells.buffer, subject.parts.buffer)
  } else if (kind === 'detail') {
    const detail = detailMap(picture)
    send({ detail }, detail.cells.buffer, detail.fine.cells.buffer)
  } else if (kind === 'brightness') {
    const brightness = brightnessMap(picture)
    send({ brightness }, brightness.cells.buffer)
  } else {
    const tints = tintMap(picture)
    send({ tints }, tints.cells.buffer)
  }
})
