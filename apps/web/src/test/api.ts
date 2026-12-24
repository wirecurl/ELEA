import { vi } from 'vitest'

import type { CommandRequest } from '@/lib/api/schema.gen'

export interface ApiCall {
  method: string
  path: string
  body: unknown
}

type Handler = (call: ApiCall) => Response | Promise<Response>

export const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })

export const empty = (status = 204) => new Response(null, { status })

/** A refusal, about `assetIds` when it is about some of the assets asked for. */
export const apiError = (status: number, error: string, assetIds?: readonly string[]) =>
  json(status, { error, message: `test: ${error}`, assetIds })

let unanswered: string[] = []

/** The requests no handler answered since the last call, which `setup.ts` fails the test with. */
export function takeUnanswered(): string[] {
  const taken = unanswered
  unanswered = []
  return taken
}

/**
 * Replaces `fetch` with handlers keyed by `METHOD /path?query`, a fresh answer per call. A key without a query also
 * answers the queries no other key names. Calls without a handler fail the test. Returns the calls made, in order.
 */
export function mockApi(handlers: Record<string, Handler>): ApiCall[] {
  const calls: ApiCall[] = []
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const method = init?.method ?? 'GET'
      const path = typeof input === 'string' ? input : input instanceof URL ? input.pathname : input.url
      const body: unknown = typeof init?.body === 'string' ? JSON.parse(init.body) : undefined
      const call = { method, path, body }
      calls.push(call)
      const [route = path] = path.split('?')
      const handler = handlers[`${method} ${path}`] ?? handlers[`${method} ${route}`]
      // The viewer asks for the text of every photo, and most have none.
      if (!handler && method === 'GET' && /^\/api\/assets\/[^/]+\/text$/.test(route)) return json(200, { lines: [] })
      // The page of an album tells how many links it has, and most have none.
      if (!handler && method === 'GET' && /^\/api\/albums\/[^/]+\/links$/.test(route)) return json(200, [])
      if (!handler) {
        unanswered.push(`${method} ${path}`)
        throw new Error(`unexpected request: ${method} ${path}`)
      }
      return handler(call)
    }),
  )
  return calls
}

const isCommandRequest = (body: unknown): body is CommandRequest =>
  typeof body === 'object' &&
  body !== null &&
  'id' in body &&
  typeof body.id === 'string' &&
  'command' in body &&
  typeof body.command === 'object' &&
  body.command !== null &&
  'type' in body.command

/** The body of a call to `POST /api/commands`. */
export function commandOf(call: ApiCall | undefined): CommandRequest {
  if (!isCommandRequest(call?.body)) throw new Error(`not a command: ${JSON.stringify(call?.body)}`)
  return call.body
}

/** The commands among the calls, in order. */
export const commandsIn = (calls: ApiCall[]) =>
  calls.filter((call) => call.method === 'POST' && call.path === '/api/commands').map((call) => commandOf(call).command)

/** Answers a command as applied. */
export const applied = (call: ApiCall) => json(200, { id: commandOf(call).id, appliedAt: '2026-12-22T12:00:00Z' })
