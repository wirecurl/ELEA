import { cropOf, type Draft, photoMatrix, type Size } from '@/lib/photo-edit'

import { drawThrough, type Lut, SHAPER } from './lut'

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

/** The same lookup as `drawThrough`. */
const FRAGMENT = `#version 300 es
precision highp float;
precision highp int;
precision highp sampler2D;
precision highp sampler3D;
uniform sampler2D photo;
uniform sampler2D shaper;
uniform sampler3D table;
out vec4 result;

float shape(float channel) {
  float place = channel * ${SHAPER}.0;
  int index = min(int(place), ${SHAPER - 1});
  float low = texelFetch(shaper, ivec2(index, 0), 0).r;
  float high = texelFetch(shaper, ivec2(index + 1, 0), 0).r;
  return mix(low, high, place - float(index));
}

void main() {
  int height = textureSize(photo, 0).y;
  vec3 pixel = texelFetch(photo, ivec2(int(gl_FragCoord.x), height - 1 - int(gl_FragCoord.y)), 0).rgb;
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
  return {
    canvas,
    draw: ({ size, shaper, values }) => {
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
  const scale = Math.min(1, Math.sqrt(pixels / (width * height)))
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(width * scale))
  canvas.height = Math.max(1, Math.round(height * scale))
  const context = canvas.getContext('2d', { willReadFrequently: true })
  if (context) {
    context.imageSmoothingQuality = 'high'
    context.drawImage(image, 0, 0, canvas.width, canvas.height)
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

/** The same as pixels. */
export function cutPicture(source: HTMLCanvasElement, draft: Draft, size: Size, side: number): ImageData | undefined {
  const canvas = cut(source, draft, size, side, { willReadFrequently: true })
  return canvas && pixelsOfCanvas(canvas)
}

/** Draws a picture into a canvas, which takes the picture's size, through a table if there is one. */
export function paint(canvas: HTMLCanvasElement, picture: ImageData, lut?: Lut): void {
  const drawn = new ImageData(new Uint8ClampedArray(picture.data), picture.width, picture.height)
  if (lut) drawThrough(lut, drawn.data)
  canvas.width = picture.width
  canvas.height = picture.height
  canvas.getContext('2d')?.putImageData(drawn, 0, 0)
}

function softPainter(image: HTMLImageElement): Painter | undefined {
  const picture = smallPicture(image, SOFT_PIXELS)
  if (!picture) return undefined
  const canvas = document.createElement('canvas')
  return { canvas, draw: (lut) => paint(canvas, picture, lut), dispose: () => {} }
}
