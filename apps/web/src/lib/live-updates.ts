import { type QueryClient, useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import { meQuery } from '@/lib/api/endpoints'

/** Changes often come in bursts, such as an upload of many files; they are fetched once the burst settles. */
const SETTLE_MS = 300
/** A refused stream is opened again after these delays, the last one repeating. */
const RECONNECT_DELAYS_MS = [2_000, 5_000, 15_000, 60_000]
/** What another client's change can touch; `libraries` covers invitations and contribution rules too, `albums` links. */
const LIVE_QUERIES = [
  ['timeline'],
  ['assets'],
  ['albums'],
  ['trash'],
  ['libraries'],
  ['users'],
  ['duplicates'],
  ['notices'],
]

function seqOf(data: unknown): number | undefined {
  if (typeof data !== 'string') return undefined
  try {
    const event: unknown = JSON.parse(data)
    return typeof event === 'object' && event !== null && 'seq' in event && typeof event.seq === 'number'
      ? event.seq
      : undefined
  } catch {
    return undefined
  }
}

const refetchAll = (queryClient: QueryClient) =>
  Promise.all(LIVE_QUERIES.map((queryKey) => queryClient.invalidateQueries({ queryKey })))

/**
 * Listens to the server's change events while signed in and fetches the library again when its sequence number
 * moves, also across reconnects. The browser reopens a stream that ends by itself; one the server refused is opened
 * again here, after checking the session, which sends the app to sign-in when it has ended.
 */
export function useLiveUpdates() {
  const queryClient = useQueryClient()
  useEffect(() => {
    let source: EventSource | undefined
    let seq: number | undefined
    let failures = 0
    let settle: ReturnType<typeof setTimeout> | undefined
    let reconnect: ReturnType<typeof setTimeout> | undefined

    const connect = () => {
      const stream = new EventSource('/api/events')
      source = stream
      stream.addEventListener('change', (event) => {
        failures = 0
        const next = seqOf(event.data)
        if (next === undefined || next === seq) return
        const first = seq === undefined
        seq = next
        if (first) return
        clearTimeout(settle)
        settle = setTimeout(() => void refetchAll(queryClient), SETTLE_MS)
      })
      stream.addEventListener('error', () => {
        if (stream.readyState !== EventSource.CLOSED) return
        void queryClient.invalidateQueries({ queryKey: meQuery.queryKey })
        const delay = RECONNECT_DELAYS_MS[Math.min(failures, RECONNECT_DELAYS_MS.length - 1)]
        failures += 1
        reconnect = setTimeout(connect, delay)
      })
    }

    connect()
    return () => {
      source?.close()
      clearTimeout(settle)
      clearTimeout(reconnect)
    }
  }, [queryClient])
}
