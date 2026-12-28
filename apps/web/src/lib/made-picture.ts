import { skipToken, useQuery } from '@tanstack/react-query'

import { isApiError, probe } from './api/client'

/** How long a photo is looked at before a picture is asked for, so that none is made of those stepped past. */
const LOOK_MS = 250
/** Asks for about a minute, first after half a second and at last every ten. */
const TRIES = 12
const wait = (tries: number) => Math.min(500 * 1.5 ** tries, 10_000)

/** Whether there is a picture at `url`, which the server makes when it is first asked for. */
export const useMadePicture = (url: string | undefined) =>
  useQuery({
    queryKey: ['made-picture', url],
    queryFn: url
      ? async ({ signal }) => {
          await new Promise((resolve) => setTimeout(resolve, LOOK_MS))
          signal.throwIfAborted()
          const { status } = await probe(url, signal)
          return status !== 204
        }
      : skipToken,
    retry: (tries, error) => isApiError(error, 'not_ready') && tries < TRIES,
    retryDelay: wait,
    staleTime: Infinity,
  })
