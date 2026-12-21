/** Codes the client sets itself, beside the ones the server sends. */
export const NETWORK_ERROR = 'network_error'
export const INVALID_RESPONSE = 'invalid_response'

/** A failed API call: the server's `{ error, message }`, or a client code with status 0 when no answer came. */
export class ApiError extends Error {
  readonly status: number
  readonly code: string

  constructor(status: number, code: string, message: string) {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.code = code
  }
}

export function isApiError(error: unknown, code?: string): error is ApiError {
  return error instanceof ApiError && (code === undefined || error.code === code)
}

/** Thrown by a decoder when a body does not have the expected shape. */
export class DecodeError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'DecodeError'
  }
}

export type Decoder<T> = (value: unknown) => T

export interface RequestOptions {
  method?: 'GET' | 'POST' | 'DELETE'
  body?: unknown
  signal?: AbortSignal
}

/** Calls the API and decodes the JSON answer. */
export async function requestJson<T>(path: string, decode: Decoder<T>, options: RequestOptions = {}): Promise<T> {
  const response = await send(path, options)
  try {
    return decode(await response.json())
  } catch (error) {
    throw new ApiError(response.status, INVALID_RESPONSE, `${path}: ${String(error)}`)
  }
}

/** Calls the API for an answer without a body (204). */
export async function requestEmpty(path: string, options: RequestOptions = {}): Promise<void> {
  await send(path, options)
}

async function send(path: string, { method = 'GET', body, signal }: RequestOptions): Promise<Response> {
  const headers = new Headers({ Accept: 'application/json' })
  if (body !== undefined) headers.set('Content-Type', 'application/json')

  let response: Response
  try {
    response = await fetch(path, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      credentials: 'same-origin',
      signal,
    })
  } catch (error) {
    // A cancelled query must stay a cancellation, not turn into a network error.
    if (signal?.aborted) throw error
    throw new ApiError(0, NETWORK_ERROR, `${path}: ${String(error)}`)
  }

  if (!response.ok) throw await errorFrom(path, response)
  return response
}

async function errorFrom(path: string, response: Response): Promise<ApiError> {
  const body: unknown = await response.json().catch(() => undefined)
  if (typeof body === 'object' && body !== null && 'error' in body && 'message' in body) {
    const { error, message } = body
    if (typeof error === 'string' && typeof message === 'string') return new ApiError(response.status, error, message)
  }
  return new ApiError(response.status, INVALID_RESPONSE, `${path}: HTTP ${response.status} without an error body`)
}
