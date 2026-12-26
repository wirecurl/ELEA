import { afterEach, beforeEach, expect, test, vi } from 'vitest'

import type { BrightnessRange } from '@/lib/api/schema.gen'

import { type Lut, SHAPER } from './lut'
import { painterFor } from './painter'

/** What the canvases of a test hold, each in one grey: a photo, and what the graphics card makes of it. */
let photo = 0
let card = 0
let lost = false
let read = 0

const greys = new WeakMap<object, number>()

function flat(canvas: HTMLCanvasElement) {
  return {
    drawImage: (source: object) =>
      greys.set(canvas, source instanceof HTMLImageElement ? photo : (greys.get(source) ?? 0)),
    getImageData: (_left: number, _top: number, width: number, height: number) => {
      read += 1
      return new ImageData(new Uint8ClampedArray(width * height * 4).fill(greys.get(canvas) ?? 0), width, height)
    },
    putImageData: ({ data }: ImageData) => greys.set(canvas, data[0]),
  }
}

/** A context that takes every call and draws `card`. */
function drawing(canvas: HTMLCanvasElement) {
  const known: Record<string, unknown> = {
    LINK_STATUS: 1,
    getParameter: () => 8192,
    getProgramParameter: () => true,
    getExtension: () => null,
    isContextLost: () => lost,
    drawArrays: () => greys.set(canvas, card),
  }
  return new Proxy(known, { get: (all, name) => (typeof name === 'string' && name in all ? all[name] : () => ({})) })
}

const image = () => {
  const made = new Image()
  Object.defineProperties(made, { naturalWidth: { value: 40 }, naturalHeight: { value: 30 } })
  return made
}

/** A table that leaves everything as it is. */
function plain(size: number): Lut {
  const values = new Float32Array(size ** 3 * 3)
  for (let index = 0; index < size ** 3; index += 1) {
    const steps = [index % size, Math.floor(index / size) % size, Math.floor(index / size ** 2)]
    values.set(
      steps.map((step) => step / (size - 1)),
      index * 3,
    )
  }
  return { size, values, shaper: Float32Array.from({ length: SHAPER + 1 }, (_, index) => index / SHAPER) }
}

beforeEach(() => {
  photo = 150
  card = 150
  lost = false
  read = 0
  const contexts = new WeakMap<object, unknown>()
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (this: HTMLCanvasElement, kind) {
    if (!contexts.has(this)) contexts.set(this, kind === '2d' ? flat(this) : drawing(this))
    return contexts.get(this) as never
  })
})

afterEach(() => vi.restoreAllMocks())

test('what is shown is a copy of what the graphics card drew', () => {
  const painter = painterFor(image(), false)
  expect(painter?.draw(plain(3))).toBe(true)
  expect(painter && greys.get(painter.canvas)).toBe(150)
  expect(painter?.canvas.getContext('2d')).toHaveProperty('putImageData')
})

test('black of a photo that is none is a failure', () => {
  card = 0
  expect(painterFor(image(), false)?.draw(plain(3))).toBe(false)
})

test('black of a black photo is right', () => {
  photo = 3
  card = 0
  expect(painterFor(image(), false)?.draw(plain(3))).toBe(true)
})

test('a lost context is a failure', () => {
  const painter = painterFor(image(), false)
  expect(painter?.draw(plain(3))).toBe(true)
  lost = true
  expect(painter?.draw(plain(3))).toBe(false)
})

test('the picture is only read when another kind of table comes', () => {
  const painter = painterFor(image(), false)
  painter?.draw(plain(3))
  const once = read
  painter?.draw(plain(3))
  expect(read).toBe(once)
  card = 0
  expect(painter?.draw(plain(5))).toBe(false)
})

test('without the graphics card it draws the same', () => {
  card = 0
  const painter = painterFor(image(), true)
  expect(painter?.draw(plain(3))).toBe(true)
  expect(painter && greys.get(painter.canvas)).toBe(150)
})

/** A photo without changes, half of which goes over to white all over. */
function masked(range?: BrightnessRange): Lut {
  const none = { texture: 0, clarity: 0, dehaze: 0 }
  const table = plain(3)
  const white = { ...table, values: table.values.map(() => 1) }
  const layer = { table: white, exposure: 0, more: { ...none, exposure: 0 }, range }
  const coverage = { width: 1, height: 1, planes: [Uint8Array.of(128, 0, 0, 0)] }
  return { ...table, local: { ...none, exposure: 0, even: 0 }, masks: { layers: [layer], coverage } }
}

test('masks are drawn without the graphics card, too', () => {
  const painter = painterFor(image(), true)
  painter?.draw(masked())
  expect(painter && greys.get(painter.canvas)).toBe(203)
})

test('a mask leaves out what its brightness range does', () => {
  const painter = painterFor(image(), true)
  painter?.draw(masked({ low: 90, high: 100 }))
  expect(painter && greys.get(painter.canvas)).toBe(150)
})

test('a piece of the photo has the masks that are there', () => {
  const picture = document.createElement('canvas')
  picture.width = 10
  picture.height = 10
  greys.set(picture, 150)
  const lut = masked()
  if (!lut.masks) throw new Error('no masks')
  // The mask is on the right half only.
  lut.masks.coverage = {
    width: 40,
    height: 1,
    planes: [Uint8Array.from({ length: 160 }, (_, at) => (at < 80 ? 0 : 255))],
  }
  const painter = painterFor(image(), true)
  const drawnAt = (left: number) => {
    painter?.take({ picture, area: { left, top: 0, width: 0.25, height: 0.25 } })
    painter?.draw(lut)
    return painter && greys.get(painter.canvas)
  }
  expect(drawnAt(0)).toBe(150)
  expect(drawnAt(0.75)).toBe(255)
})

test('black of a piece that is none is a failure, too', () => {
  const painter = painterFor(image(), false)
  expect(painter?.draw(plain(3))).toBe(true)
  const picture = document.createElement('canvas')
  picture.width = 10
  picture.height = 10
  greys.set(picture, 150)
  painter?.take({ picture, area: { left: 0, top: 0, width: 0.25, height: 0.25 } })
  card = 0
  expect(painter?.draw(plain(3))).toBe(false)
})
