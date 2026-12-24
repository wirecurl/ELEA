import { cropOf, type Draft, photoMatrix, type Size } from '@/lib/photo-edit'

import { BLACK, DEEP, drawPicture, FADE, HIGH, HOLD, LIFT, lightMap, type LightMap, MIDDLE, RELIEF } from './even'
import { type Lut, SHAPER } from './lut'
import { SRGB_LUMINANCE } from './space'

/** Draws a photo through the table of its settings into a canvas of its own. */
export interface Painter {
  canvas: HTMLCanvasElement
  draw: (lut: Lut) => void
  dispose: () => void
}

/** The most pixels that are drawn without WebGL, so that a change stays quick. */
const SOFT_PIXELS = 1_000_000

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
// How far light is evened out, and the exposure.
uniform vec2 even;
out vec4 result;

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

vec3 cellAt(ivec2 at) {
  ivec2 cells = textureSize(map, 0);
  vec2 place = (vec2(at) + 0.5) / vec2(textureSize(photo, 0)) * vec2(cells) - 0.5;
  place = clamp(place, vec2(0), vec2(cells - 1));
  ivec2 first = ivec2(place);
  ivec2 second = min(first + 1, cells - 1);
  vec2 part = place - vec2(first);
  vec3 above = mix(texelFetch(map, first, 0).rgb, texelFetch(map, ivec2(second.x, first.y), 0).rgb, part.x);
  vec3 below = mix(texelFetch(map, ivec2(first.x, second.y), 0).rgb, texelFetch(map, second, 0).rgb, part.x);
  return mix(above, below, part.y);
}

vec3 evened(vec3 color, ivec2 at) {
  vec3 light = decode(color);
  vec3 cell = cellAt(at);
  float own = log2(dot(light, vec3(${SRGB_LUMINANCE.join()})) + float(${BLACK})) - float(${MIDDLE});
  float area = cell.x * own + cell.y;
  float seen = area + even.y;
  float lift = float(${LIFT}) * smoothstep(0.0, float(${DEEP}), -seen)
    * (1.0 - smoothstep(float(${DEEP}), float(${DEEP + FADE}), -seen));
  float shown = (lift + float(${RELIEF}) * clamp(own - area, -1.5, 1.5)) * (1.0 - cell.z);
  float gain = exp2(even.x * (shown - float(${HOLD}) * smoothstep(0.0, float(${HIGH}), seen)));
  float most = min(max(light.r, max(light.g, light.b)) * exp2(even.y), 1.0);
  return encode(min(light * gain / (1.0 + most * (gain - 1.0)), 1.0));
}

void main() {
  ivec2 at = ivec2(int(gl_FragCoord.x), textureSize(photo, 0).y - 1 - int(gl_FragCoord.y));
  vec3 pixel = texelFetch(photo, at, 0).rgb;
  if (even.x > 0.0) pixel = evened(pixel, at);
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
  const canvas = document.createElement('canvas')
  const { naturalWidth: width, naturalHeight: height } = image
  // What it last drew has to stay when the page is composed again without a change.
  const gl = canvas.getContext('webgl2', { alpha: false, antialias: false, depth: false, preserveDrawingBuffer: true })
  if (!gl || Math.max(width, height) > Number(gl.getParameter(gl.MAX_TEXTURE_SIZE))) return undefined
  const program = programOf(gl)
  if (!program) return undefined
  canvas.width = width
  canvas.height = height
  gl.viewport(0, 0, width, height)
  gl.useProgram(program)
  for (const [unit, name, target] of [
    [0, 'photo', gl.TEXTURE_2D],
    [1, 'shaper', gl.TEXTURE_2D],
    [2, 'table', gl.TEXTURE_3D],
    [3, 'map', gl.TEXTURE_2D],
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
  const evenPlace = gl.getUniformLocation(program, 'even')
  let isMapped = false
  const bringMap = () => {
    const picture = smallPicture(image, Infinity)
    if (!picture) return
    const map = lightMap(picture)
    gl.activeTexture(gl.TEXTURE3)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB32F, map.width, map.height, 0, gl.RGB, gl.FLOAT, map.cells)
    isMapped = true
  }
  return {
    canvas,
    draw: ({ even, size, shaper, values }) => {
      if (even && !isMapped) bringMap()
      gl.uniform2f(evenPlace, isMapped && even ? even.amount : 0, even?.exposure ?? 0)
      gl.activeTexture(gl.TEXTURE1)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32F, shaper.length, 1, 0, gl.RED, gl.FLOAT, shaper)
      gl.activeTexture(gl.TEXTURE2)
      gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGB32F, size, size, size, 0, gl.RGB, gl.FLOAT, values)
      gl.drawArrays(gl.TRIANGLES, 0, 3)
    },
    // The browser allows only a few contexts at a time and would take one from another canvas.
    dispose: () => gl.getExtension('WEBGL_lose_context')?.loseContext(),
  }
}

/** A photo in at most `pixels` pixels. */
export function shrunk(image: HTMLImageElement, pixels: number): HTMLCanvasElement {
  const { naturalWidth: width, naturalHeight: height } = image
  return scaled(image, { width, height }, Math.min(1, Math.sqrt(pixels / (width * height))))
}

function scaled(source: CanvasImageSource, { width, height }: Size, scale: number): HTMLCanvasElement {
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(width * scale))
  canvas.height = Math.max(1, Math.round(height * scale))
  const context = canvas.getContext('2d', { willReadFrequently: true })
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
  source: CanvasImageSource,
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
  context.imageSmoothingQuality = 'high'
  context.translate(-crop.left * scale, -crop.top * scale)
  context.transform(...photoMatrix(draft, size, scale))
  context.drawImage(source, 0, 0, size.width * scale, size.height * scale)
  return canvas
}

/** The maps of what previews are drawn from, each for many of them. */
const maps = new WeakMap<HTMLCanvasElement, LightMap>()

/** Draws what `cut` makes of `source` into a canvas, which takes its size, through a table if there is one. */
export function paintCut(
  canvas: HTMLCanvasElement,
  source: HTMLCanvasElement,
  draft: Draft,
  size: Size,
  side: number,
  lut?: Lut,
): void {
  // Light is evened out by what is where in the whole photo, so this is drawn before it is cut.
  const whole = lut?.even && paintedWhole(source, draft, size, side, lut)
  const part = cut(whole ?? source, draft, size, side, { willReadFrequently: true })
  const picture = part && pixelsOfCanvas(part)
  if (picture) paint(canvas, picture, whole ? undefined : lut)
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
  const wanted = (side * size.width) / Math.max(crop.width, crop.height) / source.width
  const canvas = scaled(source, source, Math.min(1, wanted))
  const picture = pixelsOfCanvas(canvas)
  const map = maps.get(source) ?? mapOfCanvas(source)
  if (!picture || !map) return undefined
  maps.set(source, map)
  paint(canvas, picture, lut, map)
  return canvas
}

function mapOfCanvas(canvas: HTMLCanvasElement): LightMap | undefined {
  const picture = pixelsOfCanvas(canvas)
  return picture && lightMap(picture)
}

/** Draws a picture into a canvas, which takes the picture's size, through a table if there is one. */
function paint(canvas: HTMLCanvasElement, picture: ImageData, lut?: Lut, map?: LightMap): void {
  const drawn = new ImageData(new Uint8ClampedArray(picture.data), picture.width, picture.height)
  if (lut) drawPicture(lut, drawn, map)
  canvas.width = picture.width
  canvas.height = picture.height
  canvas.getContext('2d')?.putImageData(drawn, 0, 0)
}

function softPainter(image: HTMLImageElement): Painter | undefined {
  const picture = smallPicture(image, SOFT_PIXELS)
  if (!picture) return undefined
  const canvas = document.createElement('canvas')
  let map: LightMap | undefined
  const draw = (lut: Lut) => {
    if (lut.even) map ??= lightMap(picture)
    paint(canvas, picture, lut, map)
  }
  return { canvas, draw, dispose: () => {} }
}
