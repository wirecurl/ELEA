import type { paths } from './schema.gen'

/** Codes the client sets itself, beside the ones the server sends. */
export const NETWORK_ERROR = 'network_error'
export const INVALID_RESPONSE = 'invalid_response'
/** The server refuses files while its disk is nearly full; nothing is wrong with them. */
export const INSUFFICIENT_STORAGE = 'insufficient_storage'
/** The share with the originals is out of reach; the server takes files again once it is back. */
export const ORIGINALS_UNAVAILABLE = 'originals_unavailable'
/** The browser no longer gets at a file the user picked. */
export const FILE_UNREADABLE = 'file_unreadable'

/** A failed API call: the server's `{ error, message }`, or a client code with status 0 when no answer came. */
export class ApiError extends Error {
  readonly status: number
  readonly code: string
  /** For errors about some of the assets a request names: those assets. */
  readonly assetIds: readonly string[]

  constructor(status: number, code: string, message: string, assetIds: readonly string[] = []) {
    super(message)
    this.name = 'ApiError'
    this.status = status
    this.code = code
    this.assetIds = assetIds
  }
}

/** The server takes no files for now, whichever they are. */
export const takesNothing = (error: unknown) =>
  isApiError(error, INSUFFICIENT_STORAGE) || isApiError(error, ORIGINALS_UNAVAILABLE)

export function isApiError(error: unknown, code?: string): error is ApiError {
  return error instanceof ApiError && (code === undefined || error.code === code)
}

/** A failure that may pass when the same request is sent again: no answer, or a server error. */
export const isTransient = (error: unknown) =>
  error instanceof ApiError && (error.code === NETWORK_ERROR || error.status >= 500)

type Method = 'get' | 'post' | 'put' | 'patch' | 'delete'
type Path = keyof paths

/** The methods the server offers at `P`. */
type MethodOf<P extends Path> = { [M in Method]: paths[P][M] extends undefined ? never : M }[Method]

type Operation<P extends Path, M extends MethodOf<P>> = NonNullable<paths[P][M]>

type JsonContent<T> = T extends { content: { 'application/json': infer Body } } ? Body : undefined

type RequestBody<O> = O extends { requestBody: infer Body } ? JsonContent<Body> : undefined

type PathParams<O> = O extends { parameters: { path: infer Params extends Record<string, string | number> } }
  ? Params
  : undefined

type QueryValue = string | number | boolean | undefined

/** Query parameters that must be given when one of them is required, and may be given when all are optional. */
type QueryField<O> = O extends { parameters: { query?: never } }
  ? { query?: never }
  : O extends { parameters: { query: infer Params extends Record<string, QueryValue> } }
    ? { query: Params }
    : O extends { parameters: { query?: infer Params extends Record<string, QueryValue> } }
      ? { query?: Params }
      : { query?: never }

/** The body of the success answer, `undefined` for 204. */
type ResponseBody<O> = O extends { responses: infer R } ? JsonContent<R[keyof R & (200 | 201 | 202 | 204)]> : never

/** A key that must be given when the operation has it, and must be left out when it has not. */
type Field<K extends string, T> = [T] extends [undefined] ? { [_ in K]?: never } : { [_ in K]: T }

type Options<O> = { signal?: AbortSignal } & Field<'params', PathParams<O>> &
  QueryField<O> &
  Field<'body', RequestBody<O>>

interface UntypedOptions {
  params?: Record<string, string | number>
  query?: Record<string, QueryValue>
  body?: unknown
  signal?: AbortSignal
}

/**
 * Calls the API at the path as the OpenAPI document spells it (`/api/devices/{id}`), filling in `params` and
 * appending `query` without its undefined values. The body and the answer have the generated types; the answer is not checked at run time,
 * because the server serves this app and both are built from the same document.
 */
export function request<P extends Path, M extends MethodOf<P>>(
  method: M,
  path: P,
  ...[options]: object extends Options<Operation<P, M>>
    ? [options?: Options<Operation<P, M>>]
    : [options: Options<Operation<P, M>>]
): Promise<ResponseBody<Operation<P, M>>>
export async function request(method: Method, path: string, options: UntypedOptions = {}): Promise<unknown> {
  const filled = path.replace(/\{(\w+)\}/g, (_, name: string) => {
    const value = options.params?.[name]
    if (value === undefined) throw new Error(`${path}: no value for {${name}}`)
    return encodeURIComponent(value)
  })
  const query = Object.entries(options.query ?? {}).flatMap(([name, value]) =>
    value === undefined ? [] : [[name, String(value)]],
  )
  const url = query.length > 0 ? `${filled}?${new URLSearchParams(query).toString()}` : filled
  const headers: Record<string, string> = options.body === undefined ? {} : { 'Content-Type': 'application/json' }
  const body = options.body === undefined ? undefined : JSON.stringify(options.body)
  return send(method, url, headers, body, options.signal)
}

/** Sends a file as it is, with its name beside it. */
export async function sendFile<P extends Path>(
  path: P,
  query: Record<string, string>,
  file: File,
): Promise<ResponseBody<Operation<P, MethodOf<P> & 'post'>>> {
  const headers = { 'Content-Type': 'application/octet-stream', 'Elea-Filename': encodeURIComponent(file.name) }
  return send('post', `${path}?${new URLSearchParams(query).toString()}`, headers, file)
}

/** The answer is `any`, which the callers give the type of the operation. */
async function send(
  method: Method,
  url: string,
  headers: Record<string, string>,
  body: BodyInit | undefined,
  signal?: AbortSignal,
) {
  const response = await answer(method, url, headers, body, signal)
  // Of the answers with 202 some have a body and some say only to ask again.
  if (response.status === 204 || (response.status === 202 && !response.headers.has('Content-Type'))) return undefined
  try {
    return await response.json()
  } catch (error) {
    throw new ApiError(response.status, INVALID_RESPONSE, `${url}: ${String(error)}`)
  }
}

async function answer(
  method: Method,
  url: string,
  headers: Record<string, string>,
  body: BodyInit | undefined,
  signal: AbortSignal | undefined,
): Promise<Response> {
  let response: Response
  try {
    response = await fetch(url, {
      method: method.toUpperCase(),
      headers: { Accept: 'application/json', ...headers },
      body,
      credentials: 'same-origin',
      signal,
    })
  } catch (error) {
    // A cancelled query must stay a cancellation, not turn into a network error.
    if (signal?.aborted) throw error
    throw new ApiError(0, NETWORK_ERROR, `${url}: ${String(error)}`)
  }

  if (!response.ok) throw await errorFrom(url, response)
  return response
}

/** Asks for the first byte of a file that the server may have to make first. */
export async function probe(url: string, signal: AbortSignal): Promise<Response> {
  const response = await answer('get', url, { Range: 'bytes=0-0' }, undefined, signal)
  await response.body?.cancel()
  return response
}

/** The error of a failed answer from its parsed body, which is `undefined` when it had none. */
export function apiErrorOf(url: string, status: number, body: unknown): ApiError {
  if (typeof body === 'object' && body !== null && 'error' in body && 'message' in body) {
    const { error, message } = body
    const assetIds = 'assetIds' in body && Array.isArray(body.assetIds) ? body.assetIds : []
    if (typeof error === 'string' && typeof message === 'string') {
      return new ApiError(
        status,
        error,
        message,
        assetIds.filter((id): id is string => typeof id === 'string'),
      )
    }
  }
  return new ApiError(status, INVALID_RESPONSE, `${url}: HTTP ${status} without an error body`)
}

async function errorFrom(url: string, response: Response): Promise<ApiError> {
  return apiErrorOf(url, response.status, await response.json().catch(() => undefined))
}
