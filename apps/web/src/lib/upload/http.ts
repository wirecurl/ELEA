import { ApiError, apiErrorOf, NETWORK_ERROR } from '@/lib/api/client'

export interface HttpRequest {
  method: 'POST' | 'PATCH' | 'HEAD' | 'DELETE'
  url: string
  headers: Record<string, string>
  body?: Blob
  /** Bytes of the body sent so far. */
  onProgress?: (sent: number) => void
  signal?: AbortSignal
}

export interface HttpResponse {
  status: number
  header: (name: string) => string | null
  /** The parsed JSON body, `undefined` when there is none. */
  body: unknown
}

/**
 * Sends a request with XMLHttpRequest, since fetch reports no upload progress. An error answer rejects with its
 * `ApiError`, a request that got no answer with `network_error`, and a cancelled one with the signal's reason.
 */
export function send({ method, url, headers, body, onProgress, signal }: HttpRequest): Promise<HttpResponse> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(signal.reason)
      return
    }
    const xhr = new XMLHttpRequest()
    const onAbort = () => xhr.abort()
    signal?.addEventListener('abort', onAbort, { once: true })
    const settle = () => signal?.removeEventListener('abort', onAbort)
    xhr.open(method, url)
    xhr.setRequestHeader('Accept', 'application/json')
    for (const [name, value] of Object.entries(headers)) xhr.setRequestHeader(name, value)
    if (onProgress) xhr.upload.addEventListener('progress', (event) => onProgress(event.loaded))
    xhr.addEventListener('load', () => {
      settle()
      const parsed = parse(xhr.responseText)
      if (xhr.status >= 200 && xhr.status < 300) {
        resolve({ status: xhr.status, header: (name) => xhr.getResponseHeader(name), body: parsed })
      } else {
        reject(apiErrorOf(url, xhr.status, parsed))
      }
    })
    xhr.addEventListener('error', () => {
      settle()
      reject(new ApiError(0, NETWORK_ERROR, `${method} ${url}: no answer`))
    })
    xhr.addEventListener('abort', () => {
      settle()
      reject(signal?.reason ?? new DOMException('aborted', 'AbortError'))
    })
    xhr.send(body ?? null)
  })
}

function parse(text: string): unknown {
  if (!text) return undefined
  try {
    return JSON.parse(text)
  } catch {
    return undefined
  }
}
