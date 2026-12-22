import { describe, expect, it } from 'vitest'

import { detail, entry, summary } from '@/test/timeline'

import { tileOf } from './assets'

describe('tileOf', () => {
  it('shows a listed asset as the timeline would, on its own', () => {
    const timeline = entry('a', '2024-05', 3, { favourite: true, thumbhash: 'abc' })
    expect(tileOf(summary(timeline, { stackId: 'stack' }))).toEqual({ ...timeline, stack: undefined })
  })

  it('assumes a square for an unknown size and marks a camera RAW', () => {
    const timeline = entry('a', '2024-05')
    const [resource] = detail(timeline).resources
    if (!resource) throw new Error('the fixture has a resource')
    const tile = tileOf(
      summary(timeline, { width: null, height: 0, resources: [resource, { ...resource, id: 'raw', cameraRaw: true }] }),
    )
    expect(tile).toMatchObject({ aspectRatio: 1, raw: true })
  })
})
