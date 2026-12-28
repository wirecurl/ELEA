import { describe, expect, it } from 'vitest'

import type { DuplicateAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'

import { type FactKey, cameraName, facts, formatName, formatShutter, standouts } from './facts'

const asset = (id: string, change: Partial<DuplicateAsset> = {}): DuplicateAsset => ({
  id,
  libraryId: 'library',
  contributor: { id: 'anna', name: 'Anna Berg' },
  createdAt: '2024-05-02T08:00:00Z',
  kind: 'image',
  filename: null,
  width: 1600,
  height: 1200,
  durationMs: null,
  mimeType: 'image/jpeg',
  codec: null,
  raw: false,
  edited: false,
  size: 300_000,
  metadataTags: 40,
  capture: null,
  camera: null,
  exposure: null,
  location: null,
  place: null,
  caption: null,
  favourite: false,
  rating: null,
  keywords: [],
  albumCount: 0,
  livePhoto: false,
  stackId: null,
  shown: { resourceId: `${id}-file`, mimeType: 'image/jpeg', width: 1600, height: 1200 },
  thumbhash: null,
  ...change,
})

const context = { libraryName: () => 'Family' }
const byKey = (rows: ReturnType<typeof facts>) => new Map(rows.map((row) => [row.key, row]))

describe('facts', () => {
  it('lines up each field of the assets and marks those that differ', () => {
    const rows = byKey(
      facts(
        [
          asset('a', { filename: 'IMG_1.HEIC', mimeType: 'image/heic', width: 4032, height: 3024 }),
          asset('b', { filename: 'IMG_1.JPG' }),
        ],
        'morePixels',
        context,
      ),
    )

    expect(rows.get('filename')).toMatchObject({ values: ['IMG_1.HEIC', 'IMG_1.JPG'], differs: true })
    expect(rows.get('format')).toMatchObject({ values: ['HEIC', 'JPEG'], differs: true, deciding: false })
    expect(rows.get('library')).toMatchObject({ values: ['Family', 'Family'], differs: false })
    expect(rows.get('contributor')).toMatchObject({ values: ['Anna Berg', 'Anna Berg'], differs: false })
  })

  it('leaves out fields none of the assets has and keeps those only one has', () => {
    const rows = byKey(facts([asset('a'), asset('b', { caption: 'Lake' })], 'arrivedFirst', context))

    const absent: FactKey[] = [
      'filename',
      'camera',
      'lens',
      'aperture',
      'shutter',
      'iso',
      'focalLength',
      'codec',
      'location',
    ]
    for (const key of absent) expect(rows.has(key)).toBe(false)
    expect(rows.get('caption')).toMatchObject({ values: [undefined, 'Lake'], differs: true })
  })

  it('marks the field the keep rule decided by, even when it reads the same', () => {
    const decided = (reason: Parameters<typeof facts>[1]) =>
      facts([asset('a'), asset('b', { size: 300_001 })], reason, context)
        .filter((row) => row.deciding)
        .map((row) => row.key)

    expect(decided('largerFile')).toEqual(['size'])
    expect(byKey(facts([asset('a'), asset('b', { size: 300_001 })], 'largerFile', context)).get('size')?.differs).toBe(
      false,
    )
    expect(decided('morePixels')).toEqual(['dimensions'])
    expect(decided('originalFormat')).toEqual(['format'])
    expect(decided('moreMetadata')).toEqual(['metadata'])
    expect(decided('sharedLibrary')).toEqual(['library'])
    expect(decided('arrivedFirst')).toEqual(['arrived'])
  })

  it('says when a file has no capture time and reads the exposure', () => {
    const rows = byKey(
      facts(
        [
          asset('a', {
            capture: { local: '2024-05-01T12:00:00.000000000', offsetSeconds: 7200, source: 'offset' },
            camera: { make: 'Apple', model: 'iPhone 15 Pro', lens: null },
            exposure: { iso: 64, fNumber: 1.78, exposureTime: 0.008, focalLength: 6.765 },
          }),
          asset('b'),
        ],
        'moreMetadata',
        context,
      ),
    )

    expect(rows.get('captured')?.values[1]).toBe(m.info_no_capture_time())
    expect(rows.get('camera')?.values).toEqual(['Apple iPhone 15 Pro', undefined])
    expect(rows.get('iso')?.values[0]).toBe('64')
    expect(rows.get('aperture')?.values[0]).toBe('ƒ/1.8')
    expect(rows.get('shutter')?.values[0]).toBe(m.duplicates_seconds({ seconds: '1/125' }))
    expect(rows.get('focalLength')?.values[0]).toBe(m.duplicates_millimetres({ millimetres: '6.8' }))
  })

  it('names the place with its coordinates beneath, and the coordinates alone where no place is known', () => {
    const basel = { id: 2_661_604, city: 'Basel', region: null, countryCode: 'CH', latitude: 47.56, longitude: 7.57 }
    const rows = byKey(
      facts(
        [
          asset('a', { location: { latitude: 47.5, longitude: 7.5 }, place: basel }),
          asset('b', { location: { latitude: 47.5, longitude: 7.5 } }),
          asset('c'),
        ],
        'morePixels',
        context,
      ),
    )

    expect(rows.get('location')).toMatchObject({
      values: ['Basel, Switzerland', '47.5°, 7.5°', undefined],
      details: ['47.5°, 7.5°', undefined, undefined],
      differs: true,
    })
    expect(rows.get('size')?.details).toBeUndefined()
  })

  it('tells apart two spots of the same place by their coordinates', () => {
    const basel = { id: 2_661_604, city: 'Basel', region: null, countryCode: 'CH', latitude: 47.56, longitude: 7.57 }
    const at = (latitude: number) => ({ location: { latitude, longitude: 7.5 }, place: basel })
    const location = (assets: DuplicateAsset[]) => byKey(facts(assets, 'morePixels', context)).get('location')

    expect(location([asset('a', at(47.5)), asset('b', at(47.6))])?.differs).toBe(true)
    expect(location([asset('a', at(47.5)), asset('b', at(47.5))])?.differs).toBe(false)
  })

  it('tells stars and keywords as soon as one of them has some', () => {
    const of = (...assets: DuplicateAsset[]) => byKey(facts(assets, 'morePixels', context))
    const starred = asset('a', { rating: 4, keywords: ['Lake', 'Zoo'] })

    const rows = of(starred, asset('b'))
    expect(rows.get('rating')).toMatchObject({ values: [m.rating_stars({ count: 4 }), undefined], differs: true })
    expect(rows.get('keywords')).toMatchObject({ values: ['Lake and Zoo', undefined], differs: true })
    expect(of(starred, { ...starred, id: 'b' }).get('keywords')?.differs).toBe(false)
    expect([...of(asset('a'), asset('b')).keys()].filter((key) => key === 'rating' || key === 'keywords')).toEqual([])
  })

  it('tells the length and codec of videos only', () => {
    const rows = byKey(
      facts(
        [
          asset('a', { kind: 'video', durationMs: 8000, codec: 'avc1', mimeType: 'video/mp4' }),
          asset('b', { kind: 'video', durationMs: 8000, codec: 'hvc1', mimeType: 'video/mp4' }),
        ],
        'morePixels',
        context,
      ),
    )

    expect(rows.get('duration')?.differs).toBe(false)
    expect(rows.get('codec')).toMatchObject({ values: ['H.264', 'HEVC'], differs: true })
    expect(byKey(facts([asset('a', { durationMs: 8000 })], 'morePixels', context)).has('duration')).toBe(false)
  })
})

describe('formatting', () => {
  it('names the format with its RAW and falls back to the subtype', () => {
    expect(formatName({ mimeType: 'image/heic', raw: true })).toBe('HEIC + RAW')
    expect(formatName({ mimeType: 'image/x-portable', raw: false })).toBe('X-PORTABLE')
    expect(formatName({ mimeType: null, raw: true })).toBe('RAW')
    expect(formatName({ mimeType: null, raw: false })).toBeUndefined()
  })

  it('writes short shutter speeds as fractions and long ones in seconds', () => {
    expect(formatShutter(1 / 250)).toBe(m.duplicates_seconds({ seconds: '1/250' }))
    expect(formatShutter(2.5)).toBe(m.duplicates_seconds({ seconds: '2.5' }))
  })

  it('names the camera without repeating its maker', () => {
    expect(cameraName({ make: 'Canon', model: 'Canon EOS R5', lens: null })).toBe('Canon EOS R5')
    expect(cameraName({ make: 'Apple', model: 'iPhone 15 Pro', lens: null })).toBe('Apple iPhone 15 Pro')
    expect(cameraName({ make: 'Sony', model: null, lens: null })).toBe('Sony')
    expect(cameraName(null)).toBeUndefined()
  })
})

describe('standouts', () => {
  const keys = (result: ReturnType<typeof standouts>, id: string) => result.get(id)?.map((standout) => standout.key)

  it('tells what each asset has that the others lack', () => {
    const result = standouts([
      asset('a', { width: 4032, height: 3024, location: { latitude: 1, longitude: 2 } }),
      asset('b', { favourite: true, albumCount: 2, caption: 'Lake', livePhoto: true }),
    ])

    expect(result.get('a')?.[0]).toEqual({ key: 'pixels', label: m.duplicates_standout_pixels({ factor: '6.4' }) })
    expect(keys(result, 'a')).toEqual(['pixels', 'location'])
    expect(keys(result, 'b')).toEqual(['caption', 'favourite', 'albums', 'live'])
  })

  it('names stars that others have fewer of, and keywords others have none of', () => {
    const result = standouts([
      asset('a', { rating: 5, keywords: ['Zoo'] }),
      asset('b', { rating: 2, keywords: ['Lake'] }),
      asset('c'),
    ])

    expect(result.get('a')?.map(({ label }) => label)).toEqual([m.rating_stars({ count: 5 }), m.keywords()])
    expect(keys(result, 'b')).toEqual(['rating', 'keywords'])
    expect(keys(result, 'c')).toEqual([])
    expect(keys(standouts([asset('a', { rating: 3 }), asset('b', { rating: 3 })]), 'a')).toEqual([])
  })

  it('names more pixels only for a clear lead over every other asset', () => {
    expect(keys(standouts([asset('a', { width: 1700 }), asset('b')]), 'a')).toEqual([])
    const three = standouts([asset('a', { width: 3200 }), asset('b', { width: 3200 }), asset('c')])
    expect(keys(three, 'a')).toEqual([])
  })

  it('names the format, with its RAW, when the formats differ', () => {
    const formats = standouts([asset('a', { mimeType: 'image/heic' }), asset('b')])
    expect(keys(formats, 'a')).toEqual(['format'])
    expect(keys(formats, 'b')).toEqual(['format'])
    const raw = standouts([asset('a', { raw: true }), asset('b')])
    expect(raw.get('a')).toEqual([{ key: 'format', label: 'JPEG + RAW' }])
    expect(keys(standouts([asset('a'), asset('b')]), 'a')).toEqual([])
  })

  it('counts a capture time from the file, not one the client sent', () => {
    const local = '2024-05-01T12:00:00.000000000'
    expect(keys(standouts([asset('a', { capture: { local, source: 'local' } }), asset('b')]), 'a')).toEqual([
      'captured',
    ])
    expect(keys(standouts([asset('a', { capture: { local, source: 'client' } }), asset('b')]), 'a')).toEqual([])
  })

  it('finds nothing when the assets have the same', () => {
    const result = standouts([asset('a', { favourite: true }), asset('b', { favourite: true })])
    expect(keys(result, 'a')).toEqual([])
    expect(keys(result, 'b')).toEqual([])
  })
})
