import { ApiError, INVALID_RESPONSE, request } from '@/lib/api/client'
import { cancelUpload, createdHeader, resumableServer } from '@/lib/upload/api'
import type { HttpResponse } from '@/lib/upload/http'
import { uploadResumable } from '@/lib/upload/resumable'

import type { GuestTransport } from './sender'

function arrived(url: string, { status, body }: HttpResponse): void {
  if (typeof body === 'object' && body !== null && 'bytes' in body && typeof body.bytes === 'number') return
  throw new ApiError(status, INVALID_RESPONSE, `${url}: no file in the answer`)
}

/** Sends to the album behind the link `token`. */
export const guestTransport = (token: string): GuestTransport => ({
  begin: async (name) => {
    const { id } = await request('post', '/api/public/links/{token}/batches', { params: { token }, body: { name } })
    return id
  },
  // Always in parts: a phone that loses its connection then only sends the rest of a photo again.
  send: (batch, file, callbacks) => {
    const url = `/api/public/links/${encodeURIComponent(token)}/batches/${encodeURIComponent(batch)}/files`
    const facts = { 'Elea-Filename': encodeURIComponent(file.name), ...createdHeader(file) }
    return uploadResumable(file, resumableServer(url, facts, file.size, arrived), callbacks)
  },
  cancel: cancelUpload,
})
