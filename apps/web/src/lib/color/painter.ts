import type { Adjustments } from '@/lib/api/schema.gen'
import {
  cropOf,
  type Draft,
  isTilted,
  mostEnlarged,
  photoMatrix,
  type Rect,
  type Size,
  wayBackOf,
} from '@/lib/photo-edit'
import { affine, enlargement, followedBy } from '@/lib/projection'

import { CLEARED, COARSE, type DetailMap } from './detail'
import { requestDetailMap } from './detail-maps'
import { DEEP, FADE, HIGH, HOLD, LIFT, lightMap, type LightMap, RELIEF } from './even'
import { finish } from './finish'
import { BLACK, MIDDLE } from './grid'
import {
  CLARITY,
  CLEAR,
  DENSE,
  drawPicture,
  EDGE,
  HAZED,
  type Maps,
  needsDetail,
  needsLight,
  REPAID,
  SMOOTHED,
  SPARED,
  TEXTURE,
  TINTED,
} from './local'
import { drawThrough, type Lut, SHAPER } from './lut'
import { SRGB_LUMINANCE } from './space'
import { halvings, warp } from './warp'

/** Draws a photo through the table of its settings into a canvas of its own. */
export interface Painter {
  canvas: HTMLCanvasElement
  /**
   * Everything but a vignette and grain. What needs {@link findDetail} is drawn once that was there before. `false`
   * when the graphics card failed; then only a painter without it will do.
   */
  draw: (lut: Lut) => boolean
  dispose: () => void
}

/** The most pixels that are drawn without WebGL, so that a change stays quick. */
const SOFT_PIXELS = 1_000_000

/** How many pixels tell whether the graphics card draws at all. */
const PROBE_PIXELS = 300
/** Up to here a photo is too dark to tell. */
const NEARLY_BLACK = 16

/** On the graphics card where that works, unless `soft` asks to do without. */
export const painterFor = (image: HTMLImageElement, soft: boolean): Painter | undefined =>
  (soft ? undefined : hardPainter(image)) ?? softPainter(image)

const VERTEX = `#version 300 es
void main() {
  // One triangle over everything.
  gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0);
}`

/** The same as `drawPicture`. */
const FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
precision highp sampler3D;
uniform sampler2D photo;
uniform sampler2D shaper;
uniform sampler3D table;
uniform sampler2D map;
uniform sampler2D areas;
uniform sampler2D fine;
// How far light is evened out, and the exposure.
uniform vec2 even;
// Texture, clarity and dehazing.
uniform vec3 detail;
// The light in the haze, and how many stops the photo gets darker without it.
uniform vec4 haze;
out vec4 result;

const vec3 LUMINANCE = vec3(${SRGB_LUMINANCE.join()});

float shape(float channel) {
  float place = channel * ${SHAPER}.0;
  int index = min(int(place), ${SHAPER - 1});
  float low = texelFetch(shaper, ivec2(index, 0), 0).r;
  float high = texelFetch(shaper, ivec2(index + 1, 0), 0).r;
  return mix(low, high, place - float(index));
}

vec3 decode(vec3 color) {
  return mix(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, lessThanEqual(color, vec3(0.04045)));
}

vec3 encode(vec3 light) {
  return mix(1.055 * pow(light, vec3(1.0 / 2.4)) - 0.055, light * 12.92, lessThanEqual(light, vec3(0.0031308)));
}

vec4 cellAt(sampler2D map, ivec2 at) {
  ivec2 cells = textureSize(map, 0);
  vec2 place = (vec2(at) + 0.5) / vec2(textureSize(photo, 0)) * vec2(cells) - 0.5;
  place = clamp(place, vec2(0), vec2(cells - 1));
  ivec2 first = ivec2(place);
  ivec2 second = min(first + 1, cells - 1);
  vec2 part = place - vec2(first);
  vec4 above = mix(texelFetch(map, first, 0), texelFetch(map, ivec2(second.x, first.y), 0), part.x);
  vec4 below = mix(texelFetch(map, ivec2(first.x, second.y), 0), texelFetch(map, second, 0), part.x);
  return mix(above, below, part.y);
}

vec4 clear(vec4 light, vec4 air, float more) {
  vec4 below = max(air - light, 0.0);
  vec4 veil = more * below * below / (below + float(${EDGE}) * air);
  vec4 dense = veil / float(${DENSE});
  return light - veil * light / sqrt(sqrt(light * light * light * light + dense * dense * dense * dense + 1e-12));
}

// Takes haze out of the light or puts it in, and tells how many stops more it gets by its detail.
float detailed(inout vec3 light, float own, ivec2 at) {
  vec4 cell = cellAt(areas, at);
  vec2 close = cellAt(fine, at).rg * 255.0;
  float area = cell.x * own + cell.y;
  float off = own - area;
  // Not pow(), which is undefined for a pixel darker than its area.
  float far = off / float(${CLEAR});
  float stronger = detail.y * float(${CLARITY}) * off / sqrt(1.0 + far * far);
  float finer = detail.x * (detail.x > 0.0 ? float(${TEXTURE}) : float(${SMOOTHED})) * float(${COARSE})
    * (close.x - 128.0) / 127.0;
  float spared = 1.0 - float(${SPARED}) * close.y / 255.0;
  if (detail.z > 0.0) {
    float part = float(${CLEARED}) * detail.z * clamp(cell.z * area + cell.w, 0.0, 1.0);
    float whole = dot(light, LUMINANCE);
    vec4 cleared = clear(vec4(light, whole), vec4(haze.rgb, dot(haze.rgb, LUMINANCE)), part / (1.0 - part));
    light = mix(light * cleared.a / (whole + 1e-6), cleared.rgb, float(${TINTED}));
  } else {
    light = mix(light, haze.rgb, float(${HAZED}) * -detail.z);
  }
  return stronger * (detail.y > 0.0 ? spared : 1.0) + finer * (detail.x > 0.0 ? spared : 1.0)
    + float(${REPAID}) * haze.a * max(detail.z, 0.0);
}

float evened(float own, ivec2 at) {
  vec4 cell = cellAt(map, at);
  float area = cell.x * own + cell.y;
  float seen = area + even.y;
  float lift = float(${LIFT}) * smoothstep(0.0, float(${DEEP}), -seen)
    * (1.0 - smoothstep(float(${DEEP}), float(${DEEP + FADE}), -seen));
  float shown = (lift + float(${RELIEF}) * clamp(own - area, -1.5, 1.5)) * (1.0 - cell.z);
  return even.x * (shown - float(${HOLD}) * smoothstep(0.0, float(${HIGH}), seen));
}

vec3 local(vec3 color, ivec2 at) {
  vec3 light = decode(color);
  float own = log2(dot(light, LUMINANCE) + float(${BLACK})) - float(${MIDDLE});
  float more = 0.0;
  if (detail != vec3(0)) more += detailed(light, own, at);
  if (even.x > 0.0) more += evened(own, at);
  float gain = exp2(more);
  float most = min(max(light.r, max(light.g, light.b)) * exp2(even.y), 1.0);
  return encode(min(light * gain / (1.0 + most * (gain - 1.0)), 1.0));
}

void main() {
  ivec2 at = ivec2(int(gl_FragCoord.x), textureSize(photo, 0).y - 1 - int(gl_FragCoord.y));
  vec3 pixel = texelFetch(photo, at, 0).rgb;
  if (even.x > 0.0 || detail != vec3(0)) pixel = local(pixel, at);
  int size = textureSize(table, 0).x;
  vec3 place = vec3(shape(pixel.r), shape(pixel.g), shape(pixel.b)) * float(size - 1);
  ivec3 start = min(ivec3(place), ivec3(size - 2));
  vec3 p = place - vec3(start);
  ivec3 one, two;
  vec3 parts;
  if (p.r >= p.g) {
    if (p.g >= p.b) { one = ivec3(1, 0, 0); two = ivec3(1, 1, 0); parts = p.rgb; }
    else if (p.r >= p.b) { one = ivec3(1, 0, 0); two = ivec3(1, 0, 1); parts = p.rbg; }
    else { one = ivec3(0, 0, 1); two = ivec3(1, 0, 1); parts = p.brg; }
  } else if (p.r >= p.b) { one = ivec3(0, 1, 0); two = ivec3(1, 1, 0); parts = p.grb; }
  else if (p.g >= p.b) { one = ivec3(0, 1, 0); two = ivec3(0, 1, 1); parts = p.gbr; }
  else { one = ivec3(0, 0, 1); two = ivec3(0, 1, 1); parts = p.bgr; }
  vec3 color = texelFetch(table, start, 0).rgb * (1.0 - parts.x)
    + texelFetch(table, start + one, 0).rgb * (parts.x - parts.y)
    + texelFetch(table, start + two, 0).rgb * (parts.y - parts.z)
    + texelFetch(table, start + 1, 0).rgb * parts.z;
  result = vec4(color, 1.0);
}`

function programOf(gl: WebGL2RenderingContext): WebGLProgram | undefined {
  const program = gl.createProgram()
  for (const [type, source] of [
    [gl.VERTEX_SHADER, VERTEX],
    [gl.FRAGMENT_SHADER, FRAGMENT],
  ] as const) {
    const shader = gl.createShader(type)
    if (!shader) return undefined
    gl.shaderSource(shader, source)
    gl.compileShader(shader)
    gl.attachShader(program, shader)
    gl.deleteShader(shader)
  }
  gl.linkProgram(program)
  return gl.getProgramParameter(program, gl.LINK_STATUS) === true ? program : undefined
}

/** On the graphics card; `undefined` where there is no WebGL 2 or the photo is too large for it. */
function hardPainter(image: HTMLImageElement): Painter | undefined {
  const card = document.createElement('canvas')
  // Some phones show a canvas of WebGL black that reads right, so what is shown is a copy.
  const canvas = document.createElement('canvas')
  const { naturalWidth: width, naturalHeight: height } = image
  const gl = card.getContext('webgl2', { alpha: false, antialias: false, depth: false })
  const context = canvas.getContext('2d', { alpha: false })
  if (!gl || !context || Math.max(width, height) > Number(gl.getParameter(gl.MAX_TEXTURE_SIZE))) return undefined
  const program = programOf(gl)
  if (!program) return undefined
  for (const each of [card, canvas]) {
    each.width = width
    each.height = height
  }
  gl.viewport(0, 0, width, height)
  gl.useProgram(program)
  for (const [unit, name, target] of [
    [0, 'photo', gl.TEXTURE_2D],
    [1, 'shaper', gl.TEXTURE_2D],
    [2, 'table', gl.TEXTURE_3D],
    [3, 'map', gl.TEXTURE_2D],
    [4, 'areas', gl.TEXTURE_2D],
    [5, 'fine', gl.TEXTURE_2D],
  ] as const) {
    gl.uniform1i(gl.getUniformLocation(program, name), unit)
    gl.activeTexture(gl.TEXTURE0 + unit)
    gl.bindTexture(target, gl.createTexture())
    gl.texParameteri(target, gl.TEXTURE_MIN_FILTER, gl.NEAREST)
    gl.texParameteri(target, gl.TEXTURE_MAG_FILTER, gl.NEAREST)
    gl.texParameteri(target, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(target, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
  }
  gl.activeTexture(gl.TEXTURE0)
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, image)
  const [evenPlace, detailPlace, hazePlace] = ['even', 'detail', 'haze'].map((name) =>
    gl.getUniformLocation(program, name),
  )
  let hasLight = false
  const bringLight = () => {
    const picture = smallPicture(image, Infinity)
    if (!picture) return
    const map = lightMap(picture)
    gl.activeTexture(gl.TEXTURE3)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB32F, map.width, map.height, 0, gl.RGB, gl.FLOAT, map.cells)
    hasLight = true
  }
  let hasDetail = false
  const bringDetail = () => {
    const map = detailMaps.get(image)
    if (!map) return
    const { width: across, height: down, cells } = map.fine
    gl.activeTexture(gl.TEXTURE4)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, map.width, map.height, 0, gl.RGBA, gl.FLOAT, map.cells)
    gl.activeTexture(gl.TEXTURE5)
    // Two bytes a cell, whose rows need not end on whole words.
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RG8, across, down, 0, gl.RG, gl.UNSIGNED_BYTE, cells)
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 4)
    gl.uniform4f(hazePlace, ...map.air, map.lost)
    hasDetail = true
  }
  let probe: ImageData | undefined
  /** Whether the card left nothing but black of a photo that is none, as a failing one does without an error. */
  const failed = (lut: Lut) => {
    probe ??= smallPicture(image, PROBE_PIXELS)
    const drawn = pixelsOfCanvas(shrunk(canvas, PROBE_PIXELS))
    if (!probe || !drawn || !isBlack(drawn.data)) return false
    const wanted = new Uint8ClampedArray(probe.data)
    drawThrough(lut, wanted)
    return !isBlack(wanted, NEARLY_BLACK)
  }
  let checked: string | undefined
  return {
    canvas,
    draw: (lut) => {
      const { local, size, shaper, values } = lut
      if (needsLight(lut) && !hasLight) bringLight()
      if (needsDetail(lut) && !hasDetail) bringDetail()
      gl.uniform2f(evenPlace, hasLight && local ? local.even : 0, local?.exposure ?? 0)
      if (hasDetail && local) gl.uniform3f(detailPlace, local.texture, local.clarity, local.dehaze)
      else gl.uniform3f(detailPlace, 0, 0, 0)
      gl.activeTexture(gl.TEXTURE1)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32F, shaper.length, 1, 0, gl.RED, gl.FLOAT, shaper)
      gl.activeTexture(gl.TEXTURE2)
      gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGB32F, size, size, size, 0, gl.RGB, gl.FLOAT, values)
      gl.drawArrays(gl.TRIANGLES, 0, 3)
      context.drawImage(card, 0, 0)
      if (gl.isContextLost()) return false
      // Reading takes time, so it is only done when something other than the values has changed.
      const kind = [size, hasLight, hasDetail].join()
      if (kind !== checked && failed(lut)) return false
      checked = kind
      return true
    },
    // The browser allows only a few contexts at a time and would take one from another canvas.
    dispose: () => gl.getExtension('WEBGL_lose_context')?.loseContext(),
  }
}

/** Whether no channel of the pixels is above `most`. */
export const isBlack = (data: Uint8ClampedArray, most = 0): boolean =>
  data.every((value, index) => index % 4 === 3 || value <= most)

/** A photo in at most `pixels` pixels. */
export function shrunk(image: HTMLImageElement | HTMLCanvasElement, pixels: number): HTMLCanvasElement {
  const { width, height } = sizeOf(image)
  return scaled(image, { width, height }, Math.min(1, Math.sqrt(pixels / (width * height))))
}

const sizeOf = (image: HTMLImageElement | HTMLCanvasElement): Size =>
  image instanceof HTMLImageElement
    ? { width: image.naturalWidth, height: image.naturalHeight }
    : { width: image.width, height: image.height }

function scaled(
  source: CanvasImageSource,
  { width, height }: Size,
  scale: number,
  settings: CanvasRenderingContext2DSettings = {},
): HTMLCanvasElement {
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(width * scale))
  canvas.height = Math.max(1, Math.round(height * scale))
  const context = canvas.getContext('2d', { ...settings, willReadFrequently: true })
  if (context) {
    context.imageSmoothingQuality = 'high'
    context.drawImage(source, 0, 0, canvas.width, canvas.height)
  }
  return canvas
}

/** The same as pixels, to work on without the graphics card. */
export const smallPicture = (image: HTMLImageElement, pixels: number): ImageData | undefined =>
  pixelsOfCanvas(shrunk(image, pixels))

const pixelsOfCanvas = (canvas: HTMLCanvasElement) =>
  canvas.getContext('2d')?.getImageData(0, 0, canvas.width, canvas.height)

/** What the crop of `draft` leaves of the photo in `source`, its longer side `side` pixels long. */
export function cut(
  source: HTMLImageElement | HTMLCanvasElement,
  draft: Draft,
  size: Size,
  side: number,
  settings: CanvasRenderingContext2DSettings = {},
): HTMLCanvasElement | undefined {
  const crop = cropOf(draft, size)
  const scale = side / Math.max(crop.width, crop.height)
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(crop.width * scale))
  canvas.height = Math.max(1, Math.round(crop.height * scale))
  const context = canvas.getContext('2d', settings)
  if (!context) return undefined
  if (isTilted(draft)) {
    warpCut(source, draft, size, crop, context, settings)
    return canvas
  }
  context.imageSmoothingQuality = 'high'
  context.translate(-crop.left * scale, -crop.top * scale)
  context.transform(...photoMatrix(draft, size, scale))
  context.drawImage(source, 0, 0, size.width * scale, size.height * scale)
  return canvas
}

/** Fills a canvas with what a crop leaves of a photo with a perspective. */
function warpCut(
  source: HTMLImageElement | HTMLCanvasElement,
  draft: Draft,
  size: Size,
  crop: Rect,
  context: CanvasRenderingContext2D,
  settings: CanvasRenderingContext2DSettings,
): void {
  const { width, height } = context.canvas
  const natural = sizeOf(source)
  /** From the pixels of the canvas to those of the photo in `across` x `down` pixels. */
  const backTo = (across: number, down: number) => {
    const toFrame = affine(crop.width / width, 0, 0, crop.height / height, crop.left, crop.top)
    const toPixels = affine(across / size.width, 0, 0, down / size.height, 0, 0)
    return followedBy(followedBy(toFrame, wayBackOf(draft, size)), toPixels)
  }
  const back = backTo(natural.width, natural.height)
  const met = [0, width].flatMap((x) => [0, height].map((y) => enlargement(back, { x, y })))
  // Shrinking is what the browser does best, so what is left to do is little anywhere.
  const first = scaled(source, natural, Math.min(1, 1 / Math.min(...met)), settings)
  const levels = [first]
  const most = Math.max(...met) * (first.width / natural.width)
  while (levels.length - 1 < halvings(most)) levels.push(scaled(first, first, 0.5 ** levels.length, settings))
  const pictures = levels.map(pixelsOfCanvas).filter((picture) => picture !== undefined)
  if (pictures.length < levels.length) return
  const target = context.createImageData(width, height)
  warp(pictures, backTo(first.width, first.height), target)
  context.putImageData(target, 0, 0)
}

/** The detail of what photos and previews are drawn from, once it is found. */
const detailMaps = new WeakMap<HTMLImageElement | HTMLCanvasElement, DetailMap>()
const requested = new WeakMap<HTMLImageElement | HTMLCanvasElement, Promise<void>>()

/** Finds the detail in a picture, which a painter of it and {@link paintCut} need for some tables. */
export function findDetail(source: HTMLImageElement | HTMLCanvasElement): Promise<void> {
  const known = requested.get(source)
  if (known) return known
  const find = async () => {
    const picture = source instanceof HTMLImageElement ? smallPicture(source, Infinity) : pixelsOfCanvas(source)
    if (picture) detailMaps.set(source, await requestDetailMap(picture))
  }
  const request = find()
  requested.set(source, request)
  return request
}

/** The light of what previews are drawn from, each for many of them. */
const lightMaps = new WeakMap<HTMLCanvasElement, LightMap>()

/** Draws what `cut` makes of `source` into a canvas, which takes its size, through a table if there is one. */
export function paintCut(
  canvas: HTMLCanvasElement,
  source: HTMLCanvasElement,
  draft: Draft,
  size: Size,
  side: number,
  lut?: Lut,
): void {
  // What depends on what is where in the whole photo is drawn before it is cut.
  const whole = lut?.local && paintedWhole(source, draft, size, side, lut)
  const part = cut(whole ?? source, draft, size, side, { willReadFrequently: true })
  const picture = part && pixelsOfCanvas(part)
  if (picture) paint(canvas, picture, whole ? undefined : lut, {}, draft.adjustments)
}

/** The whole photo in `source` through a table, no larger than a cut of it with a longer side of `side` pixels needs. */
function paintedWhole(
  source: HTMLCanvasElement,
  draft: Draft,
  size: Size,
  side: number,
  lut: Lut,
): HTMLCanvasElement | undefined {
  const crop = cropOf(draft, size)
  const wanted =
    ((side * size.width) / Math.max(crop.width, crop.height) / source.width) * mostEnlarged(draft, size, crop)
  const canvas = scaled(source, source, Math.min(1, wanted))
  const picture = pixelsOfCanvas(canvas)
  if (!picture) return undefined
  paint(canvas, picture, lut, { light: needsLight(lut) ? lightOf(source) : undefined, detail: detailMaps.get(source) })
  return canvas
}

function lightOf(canvas: HTMLCanvasElement): LightMap | undefined {
  const picture = lightMaps.has(canvas) ? undefined : pixelsOfCanvas(canvas)
  if (picture) lightMaps.set(canvas, lightMap(picture))
  return lightMaps.get(canvas)
}

/** Draws a picture into a canvas, which takes the picture's size, through a table and with what comes last. */
function paint(canvas: HTMLCanvasElement, picture: ImageData, lut?: Lut, maps?: Maps, last: Adjustments = {}): void {
  const drawn = new ImageData(new Uint8ClampedArray(picture.data), picture.width, picture.height)
  if (lut) drawPicture(lut, drawn, maps)
  finish(drawn, last)
  canvas.width = picture.width
  canvas.height = picture.height
  canvas.getContext('2d')?.putImageData(drawn, 0, 0)
}

function softPainter(image: HTMLImageElement): Painter | undefined {
  const picture = smallPicture(image, SOFT_PIXELS)
  if (!picture) return undefined
  const canvas = document.createElement('canvas')
  let light: LightMap | undefined
  const draw = (lut: Lut) => {
    if (needsLight(lut)) light ??= lightMap(picture)
    paint(canvas, picture, lut, { light, detail: detailMaps.get(image) })
    return true
  }
  return { canvas, draw, dispose: () => {} }
}
