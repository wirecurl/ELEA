import { expect, it } from 'vitest'

import type { Pin } from '@/lib/api/schema.gen'

import { isPinned, pinsAfter } from './pins'

const favourites: Pin = { kind: 'favourites' }
const videos: Pin = { kind: 'collection', collection: 'videos' }
const raw: Pin = { kind: 'collection', collection: 'raw' }
const album: Pin = { kind: 'album', albumId: 'a' }
const pins = [favourites, videos, album]

it('tells pins apart by what they are of', () => {
  expect(isPinned(pins, { kind: 'collection', collection: 'videos' })).toBe(true)
  expect(isPinned(pins, raw)).toBe(false)
  expect(isPinned(pins, { kind: 'album', albumId: 'b' })).toBe(false)
  expect(isPinned([{ kind: 'person', personId: 'a' }], album)).toBe(false)
})

it.each([
  [{ type: 'pin', pin: raw }, [...pins, raw]],
  [{ type: 'pin', pin: videos }, pins],
  [{ type: 'unpin', pin: videos }, [favourites, album]],
  [{ type: 'unpin', pin: raw }, pins],
  [{ type: 'movePin', pin: album, before: favourites }, [album, favourites, videos]],
  [{ type: 'movePin', pin: favourites, before: album }, [videos, favourites, album]],
  [{ type: 'movePin', pin: favourites }, [videos, album, favourites]],
  [{ type: 'movePin', pin: videos, before: videos }, pins],
  [{ type: 'movePin', pin: videos, before: raw }, [favourites, album, videos]],
  [{ type: 'movePin', pin: raw, before: videos }, pins],
] as const)('follows %o', (command, expected) => {
  expect(pinsAfter(pins, command)).toEqual(expected)
})
