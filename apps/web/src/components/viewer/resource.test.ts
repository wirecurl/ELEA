import { describe, expect, it } from 'vitest'

import type { AssetResource } from '@/lib/api/schema.gen'
import { UNEDITED } from '@/lib/photo-edit'
import { detail, entry } from '@/test/timeline'

import { originalPicture, shownResource, untouchedResource, zoomOriginal } from './resource'

const photo = detail(entry('p', '2024-06'))
const [jpeg] = photo.resources
const file = (id: string, extra: Partial<AssetResource>): AssetResource => ({
  ...(jpeg ?? photo.resources[0]),
  id,
  sha256: id.padEnd(64, '0'),
  ...extra,
})
const raw = file('p-raw', { role: 'alternatePhoto', mimeType: 'image/x-sony-arw', cameraRaw: true })
const plain = (id: string) => file(id, { role: 'photo' })
const resources = (...files: AssetResource[]) => ({ ...photo, resources: files })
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
      mimeType: 'image/png',
      url: '/api/assets/p/resources/p-edit/original',
      jpeg: '/api/assets/p/unedited?v=p-edit',
      width: 3000,
      height: 2000,
    })
  })

  it('is the picture of the edit, also of a file the browser does not show', () => {
    const settings = { ...UNEDITED, quarterTurns: 1 }
    const rendering = { id: 'p-drawn', width: 2000, height: 3000, size: 1 }
    const edited = { ...photo, display: 'raw' as const, resources: [...photo.resources, raw] }
    expect(zoomOriginal({ ...edited, edit: { settings, state: 'ready', rendering } })).toEqual({
      mimeType: 'image/jpeg',
      url: '/api/assets/p/resources/p-drawn/original',
      width: 2000,
      height: 3000,
    })
    // Until it is drawn the photo shows without it.
    const pending = zoomOriginal({ ...edited, edit: { settings, state: 'pending', rendering: null } })
    expect(pending?.url).toBe('/api/assets/p/resources/p-raw/original')
  })

  it('comes with a JPEG for browsers that do not show its format, unless nobody knows that', () => {
    expect(zoomOriginal({ ...photo, display: 'raw', resources: [...photo.resources, raw] })).toEqual({
      mimeType: 'image/x-sony-arw',
      url: '/api/assets/p/resources/p-raw/original',
      jpeg: '/api/assets/p/unedited?v=p-raw',
      width: 3000,
      height: 2000,
    })
    expect(zoomOriginal({ ...photo, resources: [file('p-r', { mimeType: null })] })).toBeUndefined()
  })

  it('is none for a video or a photo of unknown size', () => {
    expect(zoomOriginal({ ...photo, kind: 'video' })).toBeUndefined()
    expect(zoomOriginal({ ...photo, width: null })).toBeUndefined()
  })
})

describe('the untouched photo', () => {
  it('is there beside the edit of a phone, the processed one first, whenever it arrived', () => {
    const dng = file('p-0', { role: 'photo', mimeType: 'image/x-adobe-dng', cameraRaw: true })
    expect(untouchedResource(resources(edit, plain('p-r')))?.id).toBe('p-r')
    expect(untouchedResource(resources(dng, edit, plain('p-r')))?.id).toBe('p-r')
    expect(untouchedResource(resources(dng, edit))?.id).toBe('p-0')
  })

  it('is the first of those that came one after the other', () => {
    expect(untouchedResource(resources(plain('p-3'), plain('p-1'), plain('p-2')))?.id).toBe('p-1')
  })

  it('is none when the photo shows as taken', () => {
    expect(untouchedResource(photo)).toBeUndefined()
    expect(untouchedResource(resources(plain('p-r'), raw))).toBeUndefined()
    expect(untouchedResource({ ...resources(plain('p-r'), raw), display: 'raw' })).toBeUndefined()
    expect(untouchedResource(resources(edit))).toBeUndefined()
    expect(untouchedResource({ ...resources(edit, plain('p-r')), kind: 'video' })).toBeUndefined()
  })
})

describe('the picture of the original', () => {
  const rendering = { id: 'p-drawn', width: 2000, height: 3000, size: 1 }
  const drawn = { settings: UNEDITED, state: 'ready', rendering } as const

  it('goes back before an edit made here once it is drawn', () => {
    expect(originalPicture({ ...photo, edit: drawn }, true)).toMatchObject({
      preview: '/api/assets/p/preview?unedited=true&v=p-r',
      file: { id: 'p-r' },
      full: { url: '/api/assets/p/resources/p-r/original', width: 3000, height: 2000 },
    })
    expect(
      originalPicture({ ...photo, edit: { settings: UNEDITED, state: 'pending', rendering: null } }, false),
    ).toBeUndefined()
  })

  it('goes back before the edit of a phone, whose file stays a preview when no browser decodes it', () => {
    const heic = { ...plain('p-1'), mimeType: 'image/heic' }
    for (const edited of [false, true])
      expect(originalPicture({ ...resources(edit, heic), edit: edited ? drawn : null }, edited)).toEqual({
        preview: '/api/assets/p/resources/p-1/preview',
        file: heic,
        full: undefined,
      })
    expect(originalPicture(resources(edit, plain('p-1')), false)?.full?.url).toBe(
      '/api/assets/p/resources/p-1/original',
    )
  })
})
