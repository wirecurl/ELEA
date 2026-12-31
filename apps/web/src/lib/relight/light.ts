import { type QueryClient, queryOptions } from '@tanstack/react-query'

import { isApiError, isTransient, request } from '@/lib/api/client'
import { sensorLightUrl } from '@/lib/api/endpoints'
import type { Asset } from '@/lib/api/schema.gen'
import { RAW_PROCESS } from '@/lib/base'
import type { Source } from '@/lib/color/painter'

/** The light on the sensor behind a photo, and what the camera made of it. */
export interface SensorLight {
  /** Its picture, whose numbers are no colours. */
  picture: Source
  /** For the crate `elea-color`. */
  rendering: object
}

/** How often a picture that does not load is asked for again. Its answer may have come just before it was cleared away. */
const TRIES = 3
const wait = (tries: number) => Math.min(500 * 1.5 ** tries, 10_000)

/** Whether a photo has a RAW, from whose sensor data its edits may start. */
export const hasRaw = ({ kind, resources }: Asset): boolean =>
  kind === 'image' && resources.some(({ cameraRaw }) => cameraRaw)

/**
 * The light behind a photo that shows the file with the id `shown`; `refused` when no edit can start from it, and
 * `newer` when that is for a later version. The server makes it when it is first asked for, which takes a small one a
 * minute and longer, so it is asked again until then.
 */
export const sensorLightQuery = (asset: Asset, shown: string) =>
  queryOptions({
    queryKey: ['sensor-light', asset.id, shown, asset.resources.map(({ id }) => id).toSorted()],
    queryFn: async ({ signal }): Promise<SensorLight | 'refused' | 'newer'> => {
      const found = await request('get', '/api/assets/{id}/sensor-light', { params: { id: asset.id }, signal })
      if (found.state === 'refused') return 'refused'
      if (found.process !== RAW_PROCESS) return 'newer'
      const picture = new Image()
      signal.addEventListener('abort', () => (picture.src = ''))
      picture.src = sensorLightUrl(asset.id, shown)
      await picture.decode()
      return { picture, rendering: found.rendering }
    },
    retry: (tries, error) =>
      isApiError(error, 'not_ready') || ((isTransient(error) || !isApiError(error)) && tries < TRIES),
    retryDelay: wait,
    staleTime: Infinity,
  })

/** Has the server asked again whether edits of a photo can start from the light. */
export const forgetLight = (queryClient: QueryClient, assetId: string): void =>
  queryClient.removeQueries({ queryKey: ['sensor-light', assetId] })

/** The light behind a photo if the server has it now. */
export async function lightAtHand(
  queryClient: QueryClient,
  asset: Asset,
  shown: string,
): Promise<SensorLight | undefined> {
  const query = sensorLightQuery(asset, shown)
  const state = queryClient.getQueryState(query.queryKey)
  // An editor waits for it, which may take long.
  if (state?.data === undefined && state?.fetchStatus !== undefined && state.fetchStatus !== 'idle') return undefined
  const found = await queryClient.fetchQuery({ ...query, retry: false }).catch(() => undefined)
  return typeof found === 'object' ? found : undefined
}
