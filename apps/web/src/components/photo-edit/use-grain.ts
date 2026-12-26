import { useEffect, useRef, useState } from 'react'

import { type GrainShape, requestGrain } from '@/lib/color/grains'
import { type Values, wholeOf } from '@/lib/color/grid'

export interface FoundGrain {
  shape: GrainShape
  moves: Values
}

/** The grain of a shape that changes while the user looks on. Until it is found the last one stays. */
export function useGrain({ size, roughness, width, height }: Omit<GrainShape, 'whole'>): FoundGrain | undefined {
  const [found, setFound] = useState<FoundGrain>()
  const wanted = useRef<GrainShape>(undefined)
  const busy = useRef(false)

  useEffect(() => {
    wanted.current = { size, roughness, width, height, whole: wholeOf({ width, height }) }
    /** Shapes that came while one was looked for are skipped but for the last one. */
    const follow = async () => {
      if (busy.current) return
      busy.current = true
      let shape: GrainShape | undefined
      while (wanted.current !== undefined && wanted.current !== shape) {
        shape = wanted.current
        const moves = await requestGrain(shape)
        if (wanted.current !== undefined) setFound({ shape, moves })
      }
      busy.current = false
    }
    void follow()
    return () => {
      wanted.current = undefined
    }
  }, [size, roughness, width, height])

  return found
}
