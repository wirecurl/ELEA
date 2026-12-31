import { skipToken, useQuery } from '@tanstack/react-query'
import { useEffect, useEffectEvent, useRef, useState } from 'react'

import { serverInfoQuery } from '@/lib/api/endpoints'
import type { Asset } from '@/lib/api/schema.gen'
import { RAW_SINCE } from '@/lib/base'
import { hasRaw, type SensorLight, sensorLightQuery } from '@/lib/relight/light'

import { watchHands } from './hands'

type Found = SensorLight | 'refused'

/**
 * The light on the sensor behind a photo that shows the file with the id `shown`, or `refused`. `onFound` is told in the
 * moment it is there, which is once no pointer and no key is down and nobody is in a field: what is dragged must not change
 * by itself, and a field would set what it still shows when it is left.
 */
export function useSensorLight(
  asset: Asset | undefined,
  shown: string | undefined,
  onFound: (found: Found) => void,
): Found | undefined {
  const { editing = 0 } = useQuery(serverInfoQuery).data ?? {}
  const isWanted = asset !== undefined && shown !== undefined && editing >= RAW_SINCE && hasRaw(asset)
  const { data } = useQuery(
    isWanted ? sensorLightQuery(asset, shown) : { queryKey: ['sensor-light'], queryFn: skipToken },
  )
  const [found, setFound] = useState<Found>()
  const whenLetGo = useRef<(then: () => void) => void>(undefined)
  const tell = useEffectEvent(onFound)
  // Before it is there: a slider may be held since then.
  useEffect(() => {
    const ending = new AbortController()
    whenLetGo.current = watchHands(ending.signal, { fields: true })
    return () => ending.abort()
  }, [])
  useEffect(() => {
    if (data === undefined || data === 'newer') return
    whenLetGo.current?.(() => {
      setFound(data)
      tell(data)
    })
  }, [data])
  // Another file of the photo has another light.
  return found === data ? found : undefined
}
