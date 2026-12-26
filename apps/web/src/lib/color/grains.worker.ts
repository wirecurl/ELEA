import { grainOf } from './grain'
import type { GrainAnswer, GrainRequest } from './grains'

addEventListener('message', ({ data: { id, shape } }: MessageEvent<GrainRequest>) => {
  const answer: GrainAnswer = { id, moves: grainOf(shape, shape, shape.whole) }
  postMessage(answer, { transfer: [answer.moves.buffer] })
})
