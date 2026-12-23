import { describe, expect, it } from 'vitest'

import type { AssetResource } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { detail, entry } from '@/test/timeline'

import { shownResource, zoomOriginal } from './resource'

const photo = detail(entry('p', '2024-06'))
const [jpeg] = photo.resources
const file = (id: string, extra: Partial<AssetResource>): AssetResource => ({
  ...(jpeg ?? photo.resources[0]),
  id,
  sha256: id.padEnd(64, '0'),
  ...extra,
})
const raw = file('p-raw', { role: 'alternatePhoto', mimeType: 'image/x-sony-arw', cameraRaw: true })
const edit = file('p-edit', { role: 'fullSizePhoto', mimeType: 'image/png' })

describe('the file an asset shows', () => {
  it('is its photo', () => {
    expect(shownResource(photo)?.id).toBe('p-r')
  })

  it('is its edit before its photo', () => {
    expect(shownResource({ ...photo, resources: [...photo.resources, edit, raw] })?.id).toBe('p-edit')
  })

  it('is its RAW once the user chose it', () => {
    expect(shownResource({ ...photo, display: 'raw', resources: [...photo.resources, edit, raw] })?.id).toBe('p-raw')
  })

  it('is the newest of equals, then the primary one', () => {
    const newer = file('p-s', { role: 'photo' })
    expect(shownResource({ ...photo, resources: [...photo.resources, newer] })?.id).toBe('p-s')
    const sidecar = file('p-x', { role: 'sidecar', mimeType: null })
    expect(shownResource({ ...photo, resources: [sidecar, file('p-r', { role: 'adjustmentData' })] })?.id).toBe('p-r')
  })

  it('is nothing without files', () => {
    expect(shownResource({ ...photo, resources: [] })).toBeUndefined()
  })
})

describe('the original a zoomed photo shows', () => {
  it('is the file it shows, at the size the asset is shown', () => {
    expect(zoomOriginal({ ...photo, resources: [...photo.resources, edit] })).toEqual({
      resourceId: 'p-edit',
      width: 3000,
      height: 2000,
    })
  })

  it('is the picture of the edit, also of a file the browser does not show', () => {
    const settings = { ...UNEDITED, quarterTurns: 1 }
    const rendering = { id: 'p-drawn', width: 2000, height: 3000, size: 1 }
    const edited = { ...photo, display: 'raw' as const, resources: [...photo.resources, raw] }
    expect(zoomOriginal({ ...edited, edit: { settings, state: 'ready', rendering } })).toEqual({
      resourceId: 'p-drawn',
      width: 2000,
      height: 3000,
    })
    expect(zoomOriginal({ ...edited, edit: { settings, state: 'pending', rendering: null } })).toBeUndefined()
  })

  it('is none for a format the browser does not show', () => {
    expect(zoomOriginal({ ...photo, display: 'raw', resources: [...photo.resources, raw] })).toBeUndefined()
    expect(zoomOriginal({ ...photo, resources: [file('p-r', { mimeType: 'image/heic' })] })).toBeUndefined()
    expect(zoomOriginal({ ...photo, resources: [file('p-r', { mimeType: null })] })).toBeUndefined()
  })

  it('is none for a video or a photo of unknown size', () => {
    expect(zoomOriginal({ ...photo, kind: 'video' })).toBeUndefined()
    expect(zoomOriginal({ ...photo, width: null })).toBeUndefined()
  })
})
