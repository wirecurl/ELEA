import { ApiError, INVALID_RESPONSE, request } from '@/lib/api/client'
import { scanImport } from '@/lib/api/endpoints'
import type { ImportFile } from '@/lib/api/schema.gen'
import { createdHeader, resumableServer } from '@/lib/upload/api'
import type { FoundFile } from '@/lib/upload/dropped'
import { type HttpResponse, send } from '@/lib/upload/http'
import { uploadResumable } from '@/lib/upload/resumable'

import type { ImportTransport } from './uploader'

/** The most files the server lists at once. */
const PAGE = 200

const filesUrl = (importId: string) => `/api/imports/${encodeURIComponent(importId)}/files`

/** Every file the import has, whole or not. */
export async function importFiles(importId: string, signal?: AbortSignal): Promise<ImportFile[]> {
  const files: ImportFile[] = []
  for (;;) {
    const page = await request('get', '/api/imports/{id}/files', {
      params: { id: importId },
      query: { offset: files.length, limit: PAGE },
      signal,
    })
    files.push(...page.files)
    if (!page.hasMore) return files
  }
}

export const removeImportFile = (importId: string, fileId: string, signal?: AbortSignal) =>
  request('delete', '/api/imports/{id}/files/{file}', { params: { id: importId, file: fileId }, signal })

function headersOf({ file, path }: FoundFile): Record<string, string> {
  return { 'Elea-Filename': encodeURIComponent(path), ...createdHeader(file) }
}

function added(url: string, { status, body }: HttpResponse): ImportFile {
  if (typeof body === 'object' && body !== null && 'id' in body && 'name' in body) {
    const { id, name } = body
    if (
      typeof id === 'string' &&
      typeof name === 'string' &&
      'bytes' in body &&
      typeof body.bytes === 'number' &&
      'receivedBytes' in body &&
      typeof body.receivedBytes === 'number'
    ) {
      return { id, name, bytes: body.bytes, receivedBytes: body.receivedBytes }
    }
  }
  throw new ApiError(status, INVALID_RESPONSE, `${url}: no file in the answer`)
}

export const importTransport: ImportTransport = {
  files: importFiles,
  addWhole: async (importId, found, onProgress, signal) => {
    const url = filesUrl(importId)
    const headers = { ...headersOf(found), 'Upload-Complete': '?1', 'Content-Type': 'application/octet-stream' }
    return added(url, await send({ method: 'POST', url, headers, body: found.file, onProgress, signal }))
  },
  addInParts: (importId, found, callbacks) =>
    uploadResumable(
      found.file,
      resumableServer(filesUrl(importId), headersOf(found), found.file.size, added),
      callbacks,
    ),
  locationOf: (importId, fileId) => `${filesUrl(importId)}/${encodeURIComponent(fileId)}`,
  remove: removeImportFile,
  scan: scanImport,
}
