import { useEffect, useRef, useState } from 'react'

import { type GrainShape, requestGrain } from '@/lib/color/grains'
import type { Values } from '@/lib/color/grid'

/** What the pixels of a grain are, which another size or roughness leaves as they are. */
const placeOf = ({ width, height, whole }: GrainShape) =>
  [width, height, whole.left, whole.top, whole.width, whole.height].join()

/** The grain of a shape that changes while the user looks on. Until it is found, the last one of the same pixels stays. */
export function useGrain(shape: GrainShape): Values | undefined {
  const [found, setFound] = useState<{ place: string; moves: Values }>()
  const wanted = useRef<string>(undefined)
  const busy = useRef(false)
  const key = JSON.stringify(shape)

  useEffect(() => {
    wanted.current = key
    /** Shapes that came while one was looked for are skipped but for the last one. */
    const follow = async () => {
      if (busy.current) return
      busy.current = true
      let last: string | undefined
      while (wanted.current !== undefined && wanted.current !== last) {
        last = wanted.current
        const next: GrainShape = JSON.parse(last)
        const moves = await requestGrain(next)
        if (wanted.current !== undefined) setFound({ place: placeOf(next), moves })
      }
      busy.current = false
    }
    void follow()
    return () => {
      wanted.current = undefined
    }
  }, [key])

  return found?.place === placeOf(shape) ? found.moves : undefined
}
