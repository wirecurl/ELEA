import { ApiError, INVALID_RESPONSE, request } from '@/lib/api/client'
import type { ResourceRole, Uploaded } from '@/lib/api/schema.gen'

import { type HttpResponse, send } from './http'
import { type ResumableServer, uploadResumable } from './resumable'

const UPLOADS = '/api/uploads'
const VIDEO_EXTENSIONS = new Set(['3gp', 'avi', 'm2ts', 'm4v', 'mkv', 'mov', 'mp4', 'mts', 'webm'])

/** What a picked file is to its asset: a video by its media type or, when the browser knows none, its extension. */
export function roleOf(file: File): ResourceRole {
  if (file.type.startsWith('video/')) return 'video'
  if (file.type) return 'photo'
  const extension = file.name.slice(file.name.lastIndexOf('.') + 1).toLowerCase()
  return VIDEO_EXTENSIONS.has(extension) ? 'video' : 'photo'
}

/** When the file was last changed; nothing when the browser does not know, for which 0 stands. */
export const createdHeader = (file: File): Record<string, string> =>
  file.lastModified > 0 ? { 'Elea-Created': new Date(file.lastModified).toISOString() } : {}

/** The `Elea-*` headers both upload paths take. */
export function factHeaders(file: File): Record<string, string> {
  return {
    'Elea-Resource-Role': roleOf(file),
    'Elea-Filename': encodeURIComponent(file.name),
    ...createdHeader(file),
  }
}

/** The SHA-256 in lowercase hex; `undefined` outside a secure context, where browsers offer no digest. */
export async function sha256(file: Blob): Promise<string | undefined> {
  if (!globalThis.crypto?.subtle) return undefined
  const digest = await crypto.subtle.digest('SHA-256', await file.arrayBuffer())
  return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, '0')).join('')
}

/** Whether an asset the user sees has a file with these bytes. */
export async function isKnown(file: File, hash: string): Promise<boolean> {
  // A local id is required, but only a device's is looked up; a browser session is matched by the hash alone.
  const items = [{ localId: 'web', role: roleOf(file), sha256: hash }]
  const answer = await request('post', '/api/uploads/check', { body: { items } })
  return Boolean(answer.items[0]?.found)
}

function uploaded(url: string, response: HttpResponse): Uploaded {
  const { body } = response
  if (typeof body === 'object' && body !== null && 'assetId' in body && 'outcome' in body) {
    const { assetId, outcome } = body
    if (
      typeof assetId === 'string' &&
      (outcome === 'created' || outcome === 'extended' || outcome === 'alreadyPresent')
    )
      return { assetId, outcome }
  }
  throw new ApiError(response.status, INVALID_RESPONSE, `${url}: no upload answer`)
}

function integerHeader(url: string, response: HttpResponse, name: string): number {
  const value = Number(response.header(name))
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new ApiError(response.status, INVALID_RESPONSE, `${url}: no ${name} in the answer`)
  }
  return value
}

/** Uploads the whole file in one request. */
export async function uploadPlain(file: File, onProgress: (sent: number) => void, signal: AbortSignal) {
  const response = await send({
    method: 'POST',
    url: UPLOADS,
    headers: factHeaders(file),
    body: file,
    onProgress,
    signal,
  })
  return uploaded(UPLOADS, response)
}

/**
 * The server's resumable uploads below `url`: one of `size` bytes with `facts` as its headers, whose last answer is
 * read by `answer`.
 */
export function resumableServer<T>(
  url: string,
  facts: Record<string, string>,
  size: number,
  answer: (url: string, response: HttpResponse) => T,
): ResumableServer<T> {
  return {
    create: async (signal) => {
      const headers = { ...facts, 'Upload-Complete': '?0', 'Upload-Length': String(size) }
      const response = await send({ method: 'POST', url, headers, signal })
      const location = response.header('Location')
      if (!location?.startsWith(`${url}/`)) {
        throw new ApiError(response.status, INVALID_RESPONSE, `${url}: no Location in the answer`)
      }
      return location
    },
    append: async (location, offset, part, last, onProgress, signal) => {
      const headers = {
        'Upload-Offset': String(offset),
        'Upload-Complete': last ? '?1' : '?0',
        'Content-Type': 'application/partial-upload',
      }
      const response = await send({ method: 'PATCH', url: location, headers, body: part, onProgress, signal })
      if (response.status === 204) return { offset: integerHeader(location, response, 'Upload-Offset') }
      return { uploaded: answer(location, response) }
    },
    offset: async (location, signal) => {
      const response = await send({ method: 'HEAD', url: location, headers: {}, signal })
      return integerHeader(location, response, 'Upload-Offset')
    },
  }
}

export interface ResumableCallbacks {
  location?: string
  onLocation: (location: string) => void
  onOffset: (offset: number) => void
  onProgress: (sent: number) => void
  onRetry: () => void
  signal: AbortSignal
}

/** Uploads the file in parts that survive a dropped connection. */
export const uploadInParts = (file: File, callbacks: ResumableCallbacks) =>
  uploadResumable(file, resumableServer(UPLOADS, factHeaders(file), file.size, uploaded), callbacks)

/** Cancels an unfinished resumable upload, so the server drops its bytes. */
export async function cancelUpload(location: string): Promise<void> {
  await send({ method: 'DELETE', url: location, headers: {} })
}
