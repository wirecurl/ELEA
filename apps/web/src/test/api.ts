import { vi } from 'vitest'

export interface ApiCall {
  method: string
  path: string
  body: unknown
}

type Handler = (call: ApiCall) => Response | Promise<Response>

export const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })

export const empty = (status = 204) => new Response(null, { status })

export const apiError = (status: number, error: string) => json(status, { error, message: `test: ${error}` })

/**
 * Replaces `fetch` with handlers keyed by `METHOD /path`, a fresh answer per call. Calls without a
 * handler fail the test. Returns the calls made, in order.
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
      const handler = handlers[`${method} ${path}`]
      if (!handler) throw new Error(`unexpected request: ${method} ${path}`)
      return handler(call)
    }),
  )
  return calls
}
