import type { Level } from '@/lib/photo-edit'

import type { LevelRequest } from './module'

export type LevelAnswer = { level: Level | undefined } | 'failed'

/**
 * How the photo in a picture has to be straightened and tilted, by the lines in it; `undefined` when none tells. Its
 * worker and what that needs are only loaded for it, as few photos ask for it.
 */
export function findLevel(request: LevelRequest): Promise<Level | undefined> {
  const worker = new Worker(new URL('./level.worker.ts', import.meta.url), { type: 'module' })
  const answered = new Promise<Level | undefined>((resolve, reject) => {
    worker.addEventListener('message', ({ data }: MessageEvent<LevelAnswer>) => {
      if (data === 'failed') reject(new Error('the lines of the photo were not looked for'))
      else resolve(data.level)
    })
    worker.addEventListener('error', ({ message }) => reject(new Error(message)))
  })
  worker.postMessage(request)
  return answered.finally(() => worker.terminate())
}
