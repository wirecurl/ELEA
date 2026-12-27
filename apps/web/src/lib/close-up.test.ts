import { describe, expect, it } from 'vitest'

import { cutFor, grown, serves, type Sight, sightOf } from './close-up'
import { cropOf, draftOf, type Rect, turn, UNEDITED } from './photo-edit'
import { FIT } from './zoom'

const SIZE = { width: 6000, height: 4000 }
const PREVIEW = { width: 2048, height: 1365 }
const draft = draftOf(UNEDITED, SIZE)
const all: Rect = { left: 0, top: 0, ...SIZE }
const pane = { width: 900, height: 600, aspect: 1.5 }

describe('what shows of an enlarged photo', () => {
  it('is all of it when it fits, and what the pane leaves of it when it does not', () => {
    expect(sightOf(FIT, pane, all, 0.15)).toEqual({ rect: all, scale: 0.15 })
    const { rect } = sightOf({ scale: 4, x: 0.5, y: 0.25 }, pane, all, 0.6)
    expect(rect).toEqual({ left: 2250, top: 500, width: 1500, height: 1000 })
  })

  it('is measured in the frame of the crop', () => {
    const crop = { left: 1000, top: 2000, width: 1500, height: 1000 }
    const { rect } = sightOf({ scale: 2, x: 0.25, y: 0.75 }, pane, crop, 1)
    expect(rect).toEqual({ left: 1000, top: 2500, width: 750, height: 500 })
  })

  it('does not go beyond a photo that is narrower than the pane', () => {
    const upright = { left: 0, top: 0, width: 4000, height: 6000 }
    const { rect } = sightOf({ scale: 1.2, x: 0.5, y: 0.5 }, { ...pane, aspect: 2 / 3 }, upright, 0.12)
    expect(rect.left).toBe(0)
    expect(rect.width).toBeCloseTo(4000)
    expect(rect.height).toBeCloseTo(5000)
  })
})

describe('what is held of it', () => {
  const sight: Sight = { rect: { left: 2000, top: 0, width: 1000, height: 1000 }, scale: 1 }

  it('goes on around it, but not beyond the crop', () => {
    expect(grown(sight, all)).toEqual({ rect: { left: 1850, top: 0, width: 1300, height: 1300 }, scale: 1 })
    expect(grown({ rect: all, scale: 1 }, all)).toEqual({ rect: all, scale: 1 })
  })

  it('serves until the photo is moved beyond that or enlarged further', () => {
    const held = grown(sight, all)
    const moved = (left: number) => ({ rect: { ...sight.rect, left }, scale: 1 })
    expect(serves(held, sight)).toBe(true)
    expect(serves(held, moved(2150))).toBe(true)
    expect(serves(held, moved(2151))).toBe(false)
    expect(serves(held, moved(1849))).toBe(false)
    expect(serves(held, { ...sight, scale: 1.05 })).toBe(true)
    expect(serves(held, { ...sight, scale: 1.2 })).toBe(false)
  })
})

describe('what is read of the file', () => {
  const rect = { left: 1000.4, top: 500, width: 1200, height: 800 }

  it('is nothing while the preview has as many pixels', () => {
    expect(cutFor({ rect, scale: 0.34 }, draft, SIZE, PREVIEW)).toBeUndefined()
    expect(cutFor({ rect, scale: 0.4 }, draft, SIZE, PREVIEW)).toBeDefined()
    expect(cutFor({ rect, scale: 4 }, draft, PREVIEW, PREVIEW)).toBeUndefined()
  })

  it('has whole pixels of the file, and no more than it has', () => {
    const cut = cutFor({ rect, scale: 3 }, draft, SIZE, PREVIEW)
    expect(cut?.whole).toEqual(SIZE)
    expect(cut?.pixels).toEqual({ left: 1000, top: 500, width: 1201, height: 800 })
    expect(cut?.area.left).toBeCloseTo(1000 / 6000, 12)
    expect(cut?.area.width).toBeCloseTo(1201 / 6000, 12)
  })

  it('has fewer pixels where the screen does', () => {
    const half = { width: 3000, height: 2000 }
    expect(cutFor({ rect: all, scale: 0.5 }, draft, SIZE, PREVIEW)?.pixels).toEqual({ left: 0, top: 0, ...half })
    // The pixels stay those of a whole photo of that size, wherever the part begins.
    const { whole, pixels, area } = cutFor({ rect, scale: 0.45 }, draft, SIZE, PREVIEW) ?? {}
    expect(whole).toEqual({ width: 2700, height: 1800 })
    expect(pixels).toEqual({ left: 450, top: 225, width: 541, height: 360 })
    expect(area?.width).toBeCloseTo(541 / 2700, 12)
  })

  it('stays within what a graphics card takes', () => {
    const panorama = { width: 30_000, height: 1000 }
    const wide = cutFor({ rect: { left: 0, top: 0, ...panorama }, scale: 1 }, draft, panorama, PREVIEW)
    expect(wide?.pixels.width).toBe(4096)
    const { width = 0, height = 0 } = cutFor({ rect: all, scale: 1 }, draft, SIZE, PREVIEW)?.pixels ?? {}
    expect(width * height).toBeLessThanOrEqual(8_010_000)
  })

  it('is where the photo lies in its file, however it is turned and cropped', () => {
    const turned = turn(draft, 1)
    const cut = cutFor({ rect: { left: 0, top: 0, width: 400, height: 600 }, scale: 1 }, turned, SIZE, PREVIEW)
    // What is at the upper left after a turn to the right was at the lower left.
    expect(cut?.area.left).toBeCloseTo(0)
    expect(cut?.area.top).toBeCloseTo(0.9)
    expect(cut?.pixels).toEqual({ left: 0, top: 3600, width: 600, height: 400 })
  })

  it('never lies outside of the photo', () => {
    const tilted = draftOf({ ...UNEDITED, straighten: 20, perspective: { vertical: 80 } }, SIZE)
    const { area } = cutFor({ rect: cropOf(tilted, SIZE), scale: 1 }, tilted, SIZE, PREVIEW) ?? {}
    if (!area) throw new Error('nothing to read')
    expect(Math.min(area.left, area.top)).toBeGreaterThanOrEqual(0)
    expect(area.left + area.width).toBeLessThanOrEqual(1)
    expect(area.top + area.height).toBeLessThanOrEqual(1)
  })
})
