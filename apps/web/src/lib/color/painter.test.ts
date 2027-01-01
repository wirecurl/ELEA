import { afterEach, beforeEach, expect, test, vi } from 'vitest'

import type { BrightnessRange, TintRange } from '@/lib/api/schema.gen'

import { type Lut, SHAPER } from './lut'
import { findMap, inSrgb, mapsOf, painterFor, smallPicture, withMaps } from './painter'
import { alike, countAsWide, spaceOf } from './source-space'

/** What the canvases of a test hold, each in one grey: a photo, and what the graphics card makes of it. */
let photo = 0
let card = 0
let lost = false
let links = true
let read = 0
/** What the graphics card was given, by the names of the calls. */
let given: { name: string; values: unknown[] }[] = []

const greys = new WeakMap<object, number>()

function flat(canvas: HTMLCanvasElement) {
  return {
    drawImage: (source: object) =>
      greys.set(canvas, source instanceof HTMLImageElement ? photo : (greys.get(source) ?? 0)),
    getImageData: (_left: number, _top: number, width: number, height: number, settings?: ImageDataSettings) => {
      read += 1
      const data = new Uint8ClampedArray(width * height * 4).fill(greys.get(canvas) ?? 0)
      return Object.assign(new ImageData(data, width, height), { colorSpace: settings?.colorSpace ?? 'srgb' })
    },
    putImageData: ({ data }: ImageData) => greys.set(canvas, data[0]),
  }
}

/** A context that takes every call and draws `card`. */
function drawing(canvas: HTMLCanvasElement) {
  const known: Record<string, unknown> = {
    LINK_STATUS: 1,
    getParameter: () => 8192,
    getProgramParameter: () => links,
    getProgramInfoLog: () => 'no program',
    getAttachedShaders: () => [{}],
    getShaderInfoLog: () => 'no such word',
    getExtension: () => null,
    isContextLost: () => lost,
    drawArrays: () => greys.set(canvas, card),
    getUniformLocation: (_: unknown, name: string) => name,
    TEXTURE_2D: 'flat',
  }
  for (const name of [
    'shaderSource',
    'texImage2D',
    'uniform1i',
    'uniform1iv',
    'uniform2fv',
    'uniform3fv',
    'uniform4fv',
  ]) {
    known[name] = (...values: unknown[]) => given.push({ name, values })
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
  links = true
  read = 0
  given = []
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
function masked(range?: BrightnessRange, color?: TintRange): Lut {
  const none = { texture: 0, clarity: 0, dehaze: 0 }
  const table = plain(3)
  const white = { ...table, values: table.values.map(() => 1) }
  const layer = { table: white, exposure: 0, more: { ...none, exposure: 0 }, range, color }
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

test('a mask leaves out what its colour range does', () => {
  const painter = painterFor(image(), true)
  const drawnIn = (red: number) => {
    painter?.draw(masked(undefined, { red, yellow: 0, tolerance: 30 }))
    return painter && greys.get(painter.canvas)
  }
  expect(drawnIn(0)).toBe(203)
  expect(drawnIn(20)).toBe(150)
})

test('ranges that are inverted leave the mask everywhere else', () => {
  const painter = painterFor(image(), true)
  const drawn = (...ranges: Parameters<typeof masked>) => {
    painter?.draw(masked(...ranges))
    return painter && greys.get(painter.canvas)
  }
  expect(drawn({ low: 90, high: 100, inverted: true })).toBe(203)
  expect(drawn({ low: 0, high: 100, inverted: true })).toBe(150)
  expect(drawn(undefined, { red: 0, yellow: 0, tolerance: 30, inverted: true })).toBe(150)
  expect(drawn(undefined, { red: 20, yellow: 0, tolerance: 30, inverted: true })).toBe(203)
})

/** Words that GLSL ES 3.00 keeps for later. Compilers refuse them as names, and nothing else here compiles the shaders. */
const RESERVED =
  'active asm atomic_uint attribute cast class coherent common double enum extern external filter fixed goto half ' +
  'image1D image2D image3D imageBuffer imageCube inline input interface long namespace noinline noperspective output ' +
  'partition patch public readonly resource restrict sample sampler1D sizeof static subroutine superp template this ' +
  'typedef union unsigned using varying volatile writeonly'

test('the shaders use no word that their language keeps for itself', () => {
  painterFor(image(), false)
  const shaders = given.filter(({ name }) => name === 'shaderSource').map(({ values }) => String(values[1]))
  expect(shaders).toHaveLength(2)
  for (const shader of shaders) {
    const words = new Set(shader.replaceAll(/\/\/.*/g, '').match(/[a-z_]\w*/gi))
    expect(words).toContain('main')
    expect(RESERVED.split(' ').filter((word) => words.has(word))).toEqual([])
  }
})

test('a photo is drawn without the graphics card where its shaders do not work, and the console says why', () => {
  const said = vi.spyOn(console, 'error').mockImplementation(() => undefined)
  links = false
  const painter = painterFor(image(), false)
  painter?.draw(plain(3))
  expect(painter && greys.get(painter.canvas)).toBe(150)
  expect(said).toHaveBeenCalledOnce()
  expect(said.mock.calls[0].slice(1)).toEqual(['no program', 'no such word'])
  // A card that is gone for the moment says nothing about them.
  lost = true
  painterFor(image(), false)
  expect(said).toHaveBeenCalledOnce()
})

/** The same half of a mask, all of which is of a subject that is everywhere. */
function ofSubject(map = '0a'.repeat(32)): Lut {
  const lut = masked()
  const ofSubject = [Uint8Array.of(255, 0, 0, 0)]
  const masks = lut.masks && {
    layers: lut.masks.layers.map((layer) => ({ ...layer, subject: map })),
    coverage: { ...lut.masks.coverage, ofSubject },
  }
  return { ...lut, masks }
}
const mapOf = (share: number) => ({
  width: 1,
  height: 1,
  cells: Float32Array.of(0, 0, 0, share),
  parts: Uint8Array.of(255 * share),
})
const everywhere = new Map([['0a'.repeat(32), mapOf(1)]])

test('what is of a subject is there with or without the graphics card, and nothing in place of its map', () => {
  const painter = painterFor(image(), true)
  painter?.draw({ ...ofSubject(), subjects: everywhere })
  expect(painter && greys.get(painter.canvas)).toBe(255)
  const planes = () => given.findLast(({ values }) => values[0] === 'ofSubject')?.values[1]
  const card = painterFor(image(), false)
  card?.draw({ ...ofSubject(), subjects: everywhere })
  expect(planes()).toBe(1)
  card?.draw(masked())
  expect(planes()).toBe(0)
  for (const each of [painter, card]) expect(() => each?.draw(ofSubject())).toThrow('subject')
})

test('the graphics card gets both maps of a photo and is told whose each mask is', () => {
  const [one, other] = ['0a', '5b'].map((name) => name.repeat(32))
  const lut = ofSubject(one)
  const [layer] = lut.masks?.layers ?? []
  const layers = [layer, { ...layer, subject: undefined }, { ...layer, subject: other }, layer]
  const two = { ...lut, masks: lut.masks && { ...lut.masks, layers } }
  const maps = new Map([
    [one, mapOf(1)],
    [other, mapOf(0)],
  ])
  const card = painterFor(image(), false)
  card?.draw({ ...two, subjects: maps })
  expect(uniform('subjectCount')).toBe(2)
  expect(uniform('ofSecond')).toEqual([0, 0, 1, 0, 0, 0, 0, 0])
  card?.draw({ ...ofSubject(other), subjects: maps })
  expect(uniform('subjectCount')).toBe(1)
  expect(uniform('ofSecond')).toEqual([0, 0, 0, 0, 0, 0, 0, 0])
  maps.delete(other)
  for (const soft of [true, false])
    expect(() => painterFor(image(), soft)?.draw({ ...two, subjects: maps })).toThrow('subject')
})

test('a map of a subject that does not load is no reason to draw something else, and is asked for again', async () => {
  const [photograph, asked] = [image(), new Array<string>()]
  let works = false
  const decode = vi.spyOn(HTMLImageElement.prototype, 'decode').mockImplementation(function (this: HTMLImageElement) {
    asked.push(this.src)
    Object.defineProperties(this, { naturalWidth: { value: 4 }, naturalHeight: { value: 3 } })
    return works ? Promise.resolve() : Promise.reject(new Error('404'))
  })
  await expect(withMaps(photograph, ofSubject(), 'a')).rejects.toThrow('404')
  works = true
  const [{ subjects }, again] = await Promise.all([1, 2].map(() => withMaps(photograph, ofSubject(), 'a')))
  const subject = subjects?.get('0a'.repeat(32))
  expect(subject).toMatchObject({ width: 40, height: 30 })
  expect(again.subjects?.get('0a'.repeat(32))).toBe(subject)
  expect(asked.map((url) => new URL(url).pathname)).toEqual(
    [1, 2].map(() => `/api/assets/a/subject/${'0a'.repeat(32)}`),
  )
  // Another map of the same photo is another subject.
  await withMaps(photograph, ofSubject('0b'.repeat(32)), 'a')
  expect(decode).toHaveBeenCalledTimes(3)
  expect(await withMaps(photograph, masked(), 'a')).toEqual(masked())
})

test('a graphics card with too few textures is left alone', () => {
  const getContext = vi.mocked(HTMLCanvasElement.prototype.getContext)
  const usual = getContext.getMockImplementation()
  getContext.mockImplementation(function (this: HTMLCanvasElement, kind: string) {
    const context: object = usual?.call(this, kind as '2d') ?? {}
    return kind === '2d' ? context : Object.assign(context, { getParameter: () => 8 })
  } as never)
  const painter = painterFor(Object.assign(document.createElement('canvas'), { width: 4, height: 4 }), false)
  expect(painter?.draw(plain(3))).toBe(true)
  expect(given.filter(({ name }) => name === 'shaderSource')).toEqual([])
})

test('the graphics card is told which ranges are inverted once it has their maps', async () => {
  const photograph = image()
  const painter = painterFor(photograph, false)
  const color = { red: 0, yellow: 0, tolerance: 30 }
  painter?.draw(masked({ low: 0, high: 50, inverted: true }, color))
  expect(uniform('inverted')).toEqual([0, 0])
  await Promise.all([findMap(photograph, 'brightness'), findMap(photograph, 'tints')])
  painter?.draw(masked({ low: 0, high: 50, inverted: true }, color))
  expect(uniform('inverted')).toEqual([1, 0])
  painter?.draw(masked(undefined, { ...color, inverted: true }))
  expect(uniform('inverted')).toEqual([0, 1])
})

/** A photo that gets half as much light everywhere, and white where `isMasked`. */
function relit(isMasked: boolean): Lut {
  const table = plain(3)
  const relight = { ...table, values: table.values.map(() => 0.5) }
  const lut = masked()
  const layers = lut.masks?.layers.map((layer) => ({ ...layer, relight })) ?? []
  return { ...lut, relight, light: image(), masks: isMasked && lut.masks ? { ...lut.masks, layers } : undefined }
}
/** Half of the light of 150 as it is encoded. */
const HALVED = 110

test('the light of the sensor is used without the graphics card, too', () => {
  const painter = painterFor(image(), true)
  painter?.draw(relit(false))
  expect(painter && Math.abs((greys.get(painter.canvas) ?? 0) - HALVED)).toBeLessThanOrEqual(1)
  painter?.draw(relit(true))
  expect(painter && Math.abs((greys.get(painter.canvas) ?? 0) - (HALVED + 255) / 2)).toBeLessThanOrEqual(2)
})

test('the graphics card gets the light once, and is told which tables are for it', () => {
  const painter = painterFor(image(), false)
  const pictures = () =>
    given.filter(({ name, values }) => name === 'texImage2D' && values.at(-1) instanceof HTMLImageElement).length
  painter?.draw(plain(3))
  const [photoAlone, isLit] = [pictures(), () => given.findLast(({ values }) => values[0] === 'isLit')?.values[1]]
  expect([isLit(), uniform('relit')]).toEqual([0, Array(9).fill(0)])
  const lut = relit(true)
  painter?.draw(lut)
  painter?.draw(lut)
  expect(pictures()).toBe(photoAlone + 1)
  expect([isLit(), uniform('relit')]).toEqual([1, [1, 1, 0, 0, 0, 0, 0, 0, 0]])
  painter?.draw({ ...relit(false), light: lut.light })
  expect(uniform('relit')).toEqual([1, 0, 0, 0, 0, 0, 0, 0, 0])
  expect(pictures()).toBe(photoAlone + 1)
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

/** A photo of 40 x 30 pixels in Display P3. */
function wide() {
  const canvas = countAsWide(Object.assign(document.createElement('canvas'), { width: 40, height: 30 }))
  greys.set(canvas, 150)
  return canvas
}
const uniform = (name: string) => given.findLast(({ values }) => values[0] === name)?.values[1]
const pictures = () => given.filter(({ name, values }) => name === 'texImage2D' && values[2] !== undefined)

test('the graphics card gets a photo in sRGB as it is', () => {
  const photograph = image()
  painterFor(photograph, false)?.draw(plain(3))
  expect(pictures()[0].values.at(-1)).toBe(photograph)
  expect(uniform('isWide')).toBe(0)
  expect(uniform('luminance')).toEqual([0.21263900587151036, 0.7151686787677559, 0.07219231536073371])
})

test('the graphics card gets the numbers of a photo in Display P3, and turns them into sRGB', () => {
  const painter = painterFor(wide(), false)
  expect(painter?.draw(plain(3))).toBe(true)
  const sent = pictures()[0].values.at(-1)
  expect(sent).toBeInstanceOf(Uint8ClampedArray)
  expect(sent).toHaveLength(40 * 30 * 4)
  expect(uniform('isWide')).toBe(1)
  expect(uniform('luminance')).toEqual([0.22897456406974884, 0.6917385218365062, 0.079286914093745])

  // Its pieces are numbers of the same space, though nobody said so of the canvas.
  given = []
  const picture = Object.assign(document.createElement('canvas'), { width: 10, height: 10 })
  painter?.take({ picture, area: { left: 0, top: 0, width: 0.25, height: 0.25 } })
  expect(pictures()[0].values.at(-1)).toHaveLength(400)
})

test('without the graphics card the browser turns what is drawn into sRGB', () => {
  const put = vi.fn()
  const original = globalThis.ImageData
  vi.stubGlobal(
    'ImageData',
    class extends original {
      constructor(data: Uint8ClampedArray<ArrayBuffer>, width: number, height: number, settings?: ImageDataSettings) {
        super(data, width, height)
        put(settings?.colorSpace)
      }
    },
  )
  const painter = painterFor(wide(), true)
  put.mockClear()
  painter?.draw(plain(3))
  expect(put.mock.calls).toEqual([['display-p3']])
  vi.unstubAllGlobals()
})

test('what is made of a photo is drawn from in its space', async () => {
  const [photograph, narrow] = [wide(), document.createElement('canvas')]
  const made = alike(document.createElement('canvas'), photograph)
  expect([photograph, made, narrow, alike(document.createElement('canvas'), narrow)].map(spaceOf)).toEqual([
    'display-p3',
    'display-p3',
    'srgb',
    'srgb',
  ])
  expect(smallPicture(photograph, 100)?.colorSpace).toBe('display-p3')
  expect(smallPicture(image(), 100)?.colorSpace).toBe('srgb')
  await findMap(photograph, 'brightness')
  expect(mapsOf(photograph).brightness?.cells.every(Number.isFinite)).toBe(true)
})

test('a picture that shows as it is becomes one in sRGB', () => {
  const photograph = wide()
  const shown = inSrgb(photograph)
  expect(shown).not.toBe(photograph)
  expect([shown.width, shown.height, spaceOf(shown), greys.get(shown)]).toEqual([40, 30, 'srgb', 150])
  const narrow = document.createElement('canvas')
  expect(inSrgb(narrow)).toBe(narrow)
})
