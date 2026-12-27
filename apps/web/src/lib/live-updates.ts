import { type QueryClient, type QueryKey, useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import { meQuery } from '@/lib/api/endpoints'
import type { ChangeEvent } from '@/lib/api/schema.gen'
import { BATCH_KEY } from '@/lib/commands/use-batched-command'

/** Changes often come in bursts, such as an upload of many files; they are fetched once the burst settles. */
const SETTLE_MS = 300
/** The search for faces can change people for days, so they are fetched at most this often. */
const PEOPLE_MS = 5_000
/** A refused stream is opened again after these delays, the last one repeating. */
const RECONNECT_DELAYS_MS = [2_000, 5_000, 15_000, 60_000]
/** For so long a page out of sight goes on listening, so that a look at another tab costs nothing. */
const AWAY_MS = 10_000
/** What another client's change can touch; `libraries` covers invitations and contribution rules too, `albums` links. */
const LIVE_QUERIES = [
  ['timeline'],
  ['assets'],
  ['people'],
  ['albums'],
  ['trash'],
  ['libraries'],
  ['users'],
  ['duplicates'],
  ['notices'],
  ['guests'],
  ['pins'],
  ['hidden'],
]

const numberIn = (value: object, key: string): number | undefined => {
  const found: unknown = Reflect.get(value, key)
  return typeof found === 'number' ? found : undefined
}

function changeIn(data: unknown): ChangeEvent | undefined {
  if (typeof data !== 'string') return undefined
  try {
    const event: unknown = JSON.parse(data)
    if (typeof event !== 'object' || event === null) return undefined
    const [seq, librarySeq] = [numberIn(event, 'seq'), numberIn(event, 'librarySeq')]
    return seq === undefined || librarySeq === undefined ? undefined : { seq, librarySeq }
  } catch {
    return undefined
  }
}

/** Fetches again what of the library is shown, such as after a change that is no command. */
export const refetchLibrary = (queryClient: QueryClient) =>
  Promise.all(LIVE_QUERIES.map((queryKey) => queryClient.invalidateQueries({ queryKey })))

/** The timelines of a person and the searches for people, whose photos change with the people. */
const isOfPerson = ({ queryKey: [area, view, filter, , person] }: { queryKey: QueryKey }) =>
  area === 'timeline' &&
  (typeof person === 'string' ||
    (view === 'search' && typeof filter === 'object' && filter !== null && Reflect.get(filter, 'people') !== undefined))

/** Smart albums change with the people their criteria name, and a pin goes on with who takes over from a person. */
const refetchPeople = (queryClient: QueryClient) =>
  Promise.all([
    queryClient.invalidateQueries({ queryKey: ['people'] }),
    queryClient.invalidateQueries({ queryKey: ['pins'] }),
    queryClient.invalidateQueries({ queryKey: ['albums'] }),
    queryClient.invalidateQueries({ queryKey: ['assets'] }),
    queryClient.invalidateQueries({ predicate: isOfPerson }),
  ])

/**
 * Listens to the server's change events while signed in and fetches the library again when its sequence number
 * moves, also across reconnects. The browser reopens a stream that ends by itself; one the server refused is opened
 * again here, after checking the session, which sends the app to sign-in when it has ended.
 *
 * Only a page in sight listens. Over HTTP/1.1 a browser has six connections to a server for all its tabs, each stream
 * takes one, and the sixth tab would leave none to load anything.
 */
export function useLiveUpdates() {
  const queryClient = useQueryClient()
  useEffect(() => {
    let source: EventSource | undefined
    let last: ChangeEvent | undefined
    let failures = 0
    let settle: ReturnType<typeof setTimeout> | undefined
    let people: ReturnType<typeof setTimeout> | undefined
    let reconnect: ReturnType<typeof setTimeout> | undefined
    let away: ReturnType<typeof setTimeout> | undefined
    const inSight = () => document.visibilityState === 'visible'
    // A page opened out of sight fetched the library long before it listens for the first time.
    const openedInSight = inSight()

    // The batches of a change this client sends come in a burst too, only slower.
    const refetchSettled = () => {
      if (queryClient.isMutating({ mutationKey: BATCH_KEY }) > 0) settle = setTimeout(refetchSettled, SETTLE_MS)
      else void refetchLibrary(queryClient)
    }
    const connect = () => {
      const stream = new EventSource('/api/events')
      source = stream
      stream.addEventListener('change', (event) => {
        failures = 0
        const next = changeIn(event.data)
        if (next === undefined || next.seq === last?.seq) return
        const before = last
        last = next
        if (before === undefined && openedInSight) return
        if (next.librarySeq === before?.librarySeq) {
          people ??= setTimeout(() => {
            people = undefined
            void refetchPeople(queryClient)
          }, PEOPLE_MS)
          return
        }
        clearTimeout(settle)
        settle = setTimeout(refetchSettled, SETTLE_MS)
      })
      stream.addEventListener('error', () => {
        if (stream.readyState !== EventSource.CLOSED) return
        void queryClient.invalidateQueries({ queryKey: meQuery.queryKey })
        const delay = RECONNECT_DELAYS_MS[Math.min(failures, RECONNECT_DELAYS_MS.length - 1)]
        failures += 1
        if (inSight()) reconnect = setTimeout(connect, delay)
      })
    }
    const leave = () => {
      source?.close()
      clearTimeout(reconnect)
    }
    const follow = () => {
      clearTimeout(away)
      if (!inSight()) {
        away = setTimeout(leave, AWAY_MS)
      } else if (source === undefined || source.readyState === EventSource.CLOSED) {
        clearTimeout(reconnect)
        connect()
      }
    }

    if (openedInSight) connect()
    document.addEventListener('visibilitychange', follow)
    return () => {
      document.removeEventListener('visibilitychange', follow)
      clearTimeout(away)
      leave()
      clearTimeout(settle)
      clearTimeout(people)
    }
  }, [queryClient])
}
