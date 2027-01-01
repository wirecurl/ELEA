import { MAX_EXPOSURE } from '@/lib/adjustments'
import type { CropArea } from '@/lib/api/schema.gen'
import { MAX_MASKS } from '@/lib/masks'
import {
  cropOf,
  type Draft,
  isTilted,
  mostEnlarged,
  photoMatrix,
  type Rect,
  type Size,
  wayBackOf,
  WHOLE,
} from '@/lib/photo-edit'
import { affine, enlargement, followedBy } from '@/lib/projection'

import { RANGE_FADE } from './brightness'
import { loadSubject } from '@/lib/subjects'

import { PER_PLANE } from './coverage'
import { CLEARED, COARSE } from './detail'
import { DEEP, FADE, HIGH, HOLD, LIFT, lightMap, type LightMap, RELIEF } from './even'
import { finish } from './finish'
import { BLACK, MIDDLE, type Whole } from './grid'
import {
  CLARITY,
  CLEAR,
  DENSE,
  drawPicture,
  EDGE,
  HAZED,
  LEAST,
  type Maps,
  needsBrightness,
  needsDetail,
  needsLight,
  needsTints,
  REPAID,
  SMOOTHED,
  SPARED,
  subjectPlaces,
  subjectsFor,
  subjectsIn,
  TEXTURE,
  TINTED,
} from './local'
import { type Amounts, type Lut, type MaskLayers, SHAPER, type Table } from './lut'
import { type MapKind, type PhotoMaps, requestMap } from './photo-maps'
import { spaceOf } from './source-space'
import { LUMINANCE, P3_TO_SRGB, type Space } from './space'
import { NEARLY, type SubjectMap } from './subject'
import { rowsOf, TINT_CHANNELS } from './tint'
import { halvings, warp } from './warp'

/** A photo or a part of it, in any size. */
export interface Piece {
  picture: Source
  /** Where it is in the photo, whose sides go from 0 to 1. */
  area: CropArea
}

/** Draws a photo through the table of its settings into a canvas of its own, which shows it in sRGB. */
export interface Painter {
  canvas: HTMLCanvasElement
  /** Takes another piece of the photo, which shows once that is drawn. */
  take: (piece: Piece) => void
  /**
   * Everything but a vignette and grain. What needs {@link withMaps} is drawn once that was there before. `false` when
   * the graphics card failed; then only a painter without it will do.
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

/** All of a picture. */
const pieceOf = (picture: Source): Piece => ({ picture, area: WHOLE })

/** What a picture is a part of that is this `area` of it. */
const wholeAround = ({ width, height }: Size, area: CropArea): Whole => {
  const whole = { width: width / area.width, height: height / area.height }
  return { ...whole, left: area.left * whole.width, top: area.top * whole.height }
}

/** On the graphics card where that works, unless `soft` asks to do without. */
export const painterFor = (image: Source, soft: boolean): Painter | undefined =>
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
precision highp sampler2DArray;
uniform sampler2D photo;
// Where its first pixel is in the whole photo, and how large that is.
uniform vec4 whole;
// A row for the table of the photo and one for that of each mask, then the same for what they change about its light.
uniform sampler2D shaper;
uniform sampler3D table;
uniform sampler2D map;
uniform sampler2D areas;
uniform sampler2D fine;
// How far light is evened out.
uniform float even;
// Texture, clarity, dehazing and exposure.
uniform vec4 amounts;
// The light in the haze, and how many stops the photo gets darker without it.
uniform vec4 haze;
uniform int masks;
// The tables of the masks, two side by side.
uniform sampler3D maskTables;
// The coded light of the sensor, and what each channel of the photo is multiplied by for it, as with the tables above.
uniform sampler2D sensor;
uniform sampler3D relight;
uniform sampler3D maskRelights;
// Whether the light is there, and for which the photo and each mask have such a table.
uniform bool isLit;
uniform bool relit[${1 + MAX_MASKS}];
uniform sampler2DArray coverage;
// What its roots of light are multiplied with to tell how much of a subject a pixel is, and what is added. A second
// subject is below the first one.
uniform sampler2D subjects;
uniform int subjectCount;
// 1 for the masks that are of the second one.
uniform vec4 ofSecond[${MAX_MASKS / PER_PLANE}];
// From which plane on the masks have all of the subject everywhere, 0 where none is of one.
uniform int ofSubject;
uniform sampler2D brightness;
// How red a pixel is by its light, and below that how yellow.
uniform sampler2D tints;
uniform bool isTinted;
// The ends of their brightness ranges, and what they add to the amounts.
uniform vec2 ranges[${MAX_MASKS}];
// 1 for a range of brightness and one of colour that leave everything but what they tell, else 0.
uniform vec2 inverted[${MAX_MASKS}];
uniform vec4 added[${MAX_MASKS}];
// The two rows of each colour range, all 0 where there is none.
uniform vec3 tinted[${2 * MAX_MASKS}];
out vec4 result;

// The light each channel of the photo adds.
uniform vec3 luminance;
// Whether the photo and the tables are in Display P3, and how its light becomes that of sRGB.
uniform bool isWide;
const mat3 SHOWN = mat3(${[0, 1, 2].flatMap((column) => P3_TO_SRGB.map((row) => row[column])).join()});

float shape(float channel, int row) {
  float place = channel * ${SHAPER}.0;
  int index = min(int(place), ${SHAPER - 1});
  float low = texelFetch(shaper, ivec2(index, row), 0).r;
  float high = texelFetch(shaper, ivec2(index + 1, row), 0).r;
  return mix(low, high, place - float(index));
}

vec3 decode(vec3 color) {
  return mix(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, lessThanEqual(color, vec3(0.04045)));
}

vec3 encode(vec3 light) {
  return mix(1.055 * pow(light, vec3(1.0 / 2.4)) - 0.055, light * 12.92, lessThanEqual(light, vec3(0.0031308)));
}

// The cells a pixel lies between, and how far it is towards the second ones.
vec2 between(ivec2 at, ivec2 cells, out ivec2 first, out ivec2 second) {
  vec2 place = (whole.xy + vec2(at) + 0.5) / whole.zw * vec2(cells) - 0.5;
  place = clamp(place, vec2(0), vec2(cells - 1));
  first = ivec2(place);
  second = min(first + 1, cells - 1);
  return place - vec2(first);
}

// From a map of so many cells that starts at a row of a texture.
vec4 cellIn(sampler2D map, ivec2 cells, int row, ivec2 at) {
  ivec2 first, second;
  vec2 part = between(at, cells, first, second);
  first.y += row;
  second.y += row;
  vec4 above = mix(texelFetch(map, first, 0), texelFetch(map, ivec2(second.x, first.y), 0), part.x);
  vec4 below = mix(texelFetch(map, ivec2(first.x, second.y), 0), texelFetch(map, second, 0), part.x);
  return mix(above, below, part.y);
}

vec4 cellAt(sampler2D map, ivec2 at) {
  return cellIn(map, textureSize(map, 0), 0, at);
}

vec4 coveredAt(int plane, ivec2 at) {
  ivec2 first, second;
  vec2 part = between(at, textureSize(coverage, 0).xy, first, second);
  vec4 above = mix(texelFetch(coverage, ivec3(first, plane), 0),
    texelFetch(coverage, ivec3(second.x, first.y, plane), 0), part.x);
  vec4 below = mix(texelFetch(coverage, ivec3(first.x, second.y, plane), 0),
    texelFetch(coverage, ivec3(second, plane), 0), part.x);
  return mix(above, below, part.y);
}

// How red and how yellow the photo is around a pixel, whose light has these roots, and 1.
vec3 tintAt(ivec2 at, vec3 roots) {
  ivec2 first, second;
  ivec2 size = textureSize(tints, 0) / ivec2(1, 2);
  vec2 part = between(at, size, first, second);
  vec3 tint = vec3(1);
  for (int axis = 0; axis < 2; axis++) {
    ivec2 one = first + ivec2(0, axis * size.y);
    ivec2 other = second + ivec2(0, axis * size.y);
    vec4 above = mix(texelFetch(tints, one, 0), texelFetch(tints, ivec2(other.x, one.y), 0), part.x);
    vec4 below = mix(texelFetch(tints, ivec2(one.x, other.y), 0), texelFetch(tints, other, 0), part.x);
    tint[axis] = dot(mix(above, below, part.y), vec4(roots, 1));
  }
  return tint;
}

float subjectAt(int index, ivec2 at, vec3 roots) {
  ivec2 cells = textureSize(subjects, 0) / ivec2(1, subjectCount);
  float made = dot(cellIn(subjects, cells, index * cells.y, at), vec4(roots, 1));
  return clamp((made - float(${NEARLY})) / float(${1 - 2 * NEARLY}), 0.0, 1.0);
}

vec4 clear(vec4 light, vec4 air, float more) {
  vec4 below = max(air - light, 0.0);
  vec4 veil = more * below * below / (below + float(${EDGE}) * air);
  vec4 dense = veil / float(${DENSE});
  return light - veil * light / sqrt(sqrt(light * light * light * light + dense * dense * dense * dense + 1e-12));
}

// Takes haze out of the light or puts it in, and tells how many stops more it gets by its detail.
float detailed(inout vec3 light, float own, vec3 detail, ivec2 at) {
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
    float whole = dot(light, luminance);
    vec4 cleared = clear(vec4(light, whole), vec4(haze.rgb, dot(haze.rgb, luminance)), part / (1.0 - part));
    light = mix(light * cleared.a / (whole + 1e-6), cleared.rgb, float(${TINTED}));
  } else {
    light = mix(light, haze.rgb, float(${HAZED}) * -detail.z);
  }
  return stronger * (detail.y > 0.0 ? spared : 1.0) + finer * (detail.x > 0.0 ? spared : 1.0)
    + float(${REPAID}) * haze.a * max(detail.z, 0.0);
}

float evened(float own, float exposure, ivec2 at) {
  vec4 cell = cellAt(map, at);
  float area = cell.x * own + cell.y;
  float seen = area + exposure;
  float lift = float(${LIFT}) * smoothstep(0.0, float(${DEEP}), -seen)
    * (1.0 - smoothstep(float(${DEEP}), float(${DEEP + FADE}), -seen));
  float shown = (lift + float(${RELIEF}) * clamp(own - area, -1.5, 1.5)) * (1.0 - cell.z);
  return even * (shown - float(${HOLD}) * smoothstep(0.0, float(${HIGH}), seen));
}

// The colour of light that gets more stops, in a photo with this exposure.
vec3 lit(vec3 light, float more, float exposure) {
  float gain = exp2(more);
  float most = min(max(light.r, max(light.g, light.b)) * exp2(exposure), 1.0);
  return encode(min(light * gain / (1.0 + most * (gain - 1.0)), 1.0));
}

// What a table of so many steps makes of a color, which starts at a place in the texture.
vec3 through(sampler3D table, int size, ivec3 origin, int row, vec3 color) {
  vec3 place = vec3(shape(color.r, row), shape(color.g, row), shape(color.b, row)) * float(size - 1);
  ivec3 start = min(ivec3(place), ivec3(size - 2));
  vec3 p = place - vec3(start);
  start += origin;
  ivec3 one, two;
  vec3 parts;
  if (p.r >= p.g) {
    if (p.g >= p.b) { one = ivec3(1, 0, 0); two = ivec3(1, 1, 0); parts = p.rgb; }
    else if (p.r >= p.b) { one = ivec3(1, 0, 0); two = ivec3(1, 0, 1); parts = p.rbg; }
    else { one = ivec3(0, 0, 1); two = ivec3(1, 0, 1); parts = p.brg; }
  } else if (p.r >= p.b) { one = ivec3(0, 1, 0); two = ivec3(1, 1, 0); parts = p.grb; }
  else if (p.g >= p.b) { one = ivec3(0, 1, 0); two = ivec3(0, 1, 1); parts = p.gbr; }
  else { one = ivec3(0, 0, 1); two = ivec3(0, 1, 1); parts = p.bgr; }
  return texelFetch(table, start, 0).rgb * (1.0 - parts.x)
    + texelFetch(table, start + one, 0).rgb * (parts.x - parts.y)
    + texelFetch(table, start + two, 0).rgb * (parts.y - parts.z)
    + texelFetch(table, start + 1, 0).rgb * parts.z;
}

// The light of the photo after what a table changes about that of the sensor, which has this code.
vec3 changed(sampler3D table, int size, ivec3 origin, int row, vec3 light, vec3 code) {
  vec3 change = through(table, size, origin, row, code);
  return clamp((light + float(${LEAST})) * change - float(${LEAST}), 0.0, 1.0);
}

void main() {
  ivec2 at = ivec2(int(gl_FragCoord.x), textureSize(photo, 0).y - 1 - int(gl_FragCoord.y));
  vec3 pixel = texelFetch(photo, at, 0).rgb;
  vec3 light = decode(pixel);
  float whole = dot(light, luminance);
  vec4 here = amounts;
  float parts[${MAX_MASKS}];
  if (masks > 0) {
    vec2 cell = cellAt(brightness, at).xy;
    float bright = clamp(cell.x * sqrt(whole) + cell.y, 0.0, 1.0);
    vec3 tint = isTinted ? tintAt(at, sqrt(light)) : vec3(0);
    vec2 there = vec2(subjectCount > 0 ? subjectAt(0, at, sqrt(light)) : 0.0,
      subjectCount > 1 ? subjectAt(1, at, sqrt(light)) : 0.0);
    vec4 plane;
    for (int index = 0; index < masks; index++) {
      if (index % ${PER_PLANE} == 0) {
        int group = index / ${PER_PLANE};
        plane = coveredAt(group, at);
        if (there != vec2(0))
          plane = mix(plane, coveredAt(ofSubject + group, at), mix(vec4(there.x), vec4(there.y), ofSecond[group]));
      }
      vec2 ends = ranges[index];
      float left = smoothstep(0.0, 1.0, 1.0 + (bright - ends.x) / float(${RANGE_FADE}))
        * (1.0 - smoothstep(0.0, 1.0, (bright - ends.y) / float(${RANGE_FADE})));
      float leftIn = 1.0 - smoothstep(0.0, 1.0,
        length(vec2(dot(tinted[2 * index], tint), dot(tinted[2 * index + 1], tint))) - 1.0);
      parts[index] = plane[index % ${PER_PLANE}]
        * abs(inverted[index].x - left) * abs(inverted[index].y - leftIn);
      here += parts[index] * added[index];
    }
    here = clamp(here, vec4(-1, -1, -1, -${MAX_EXPOSURE}), vec4(1, 1, 1, ${MAX_EXPOSURE}));
  }
  float more = 0.0;
  bool isLocal = even > 0.0 || here.xyz != vec3(0);
  if (isLocal) {
    float own = log2(whole + float(${BLACK})) - float(${MIDDLE});
    if (here.xyz != vec3(0)) more += detailed(light, own, here.xyz, at);
    if (even > 0.0) more += evened(own, here.w, at);
  }
  vec3 code = isLit ? cellAt(sensor, at).rgb : vec3(0);
  float exposure = isLit ? max(amounts.w, 0.0) : amounts.w;
  vec3 own = relit[0] ? changed(relight, textureSize(relight, 0).x, ivec3(0), ${1 + MAX_MASKS}, light, code) : light;
  vec3 plain = through(table, textureSize(table, 0).x, ivec3(0), 0,
    isLocal || relit[0] ? lit(own, more, exposure) : pixel);
  vec3 color = plain;
  int size = textureSize(maskTables, 0).x / 2;
  int relitSize = textureSize(maskRelights, 0).x / 2;
  for (int index = 0; index < masks; index++) {
    if (parts[index] == 0.0) continue;
    ivec3 place = ivec3(index % 2, 0, index / 2);
    bool isRelit = relit[index + 1];
    vec3 its = isRelit ? changed(maskRelights, relitSize, place * relitSize, index + ${2 + MAX_MASKS}, light, code) : light;
    float exposed = amounts.w + added[index].w;
    vec3 given = isLocal || isRelit ? lit(its, more, isLit ? max(exposed, 0.0) : exposed) : pixel;
    color += parts[index] * (through(maskTables, size, place * size, index + 1, given) - plain);
  }
  if (isWide) color = encode(clamp(SHOWN * decode(clamp(color, 0.0, 1.0)), 0.0, 1.0));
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
  if (gl.getProgramParameter(program, gl.LINK_STATUS) === true) return program
  // Drawing goes on without the graphics card, slower and smaller, which nobody would take for an error.
  if (!gl.isContextLost()) {
    const logs = gl.getAttachedShaders(program)?.map((shader) => gl.getShaderInfoLog(shader)) ?? []
    console.error('the graphics card cannot draw edits', gl.getProgramInfoLog(program), ...logs)
  }
  return undefined
}

/** The textures of the shader, each in the unit of its place here. */
const TEXTURES = [
  ['photo', 'TEXTURE_2D'],
  ['shaper', 'TEXTURE_2D'],
  ['table', 'TEXTURE_3D'],
  ['map', 'TEXTURE_2D'],
  ['areas', 'TEXTURE_2D'],
  ['fine', 'TEXTURE_2D'],
  ['maskTables', 'TEXTURE_3D'],
  ['coverage', 'TEXTURE_2D_ARRAY'],
  ['brightness', 'TEXTURE_2D'],
  ['tints', 'TEXTURE_2D'],
  ['sensor', 'TEXTURE_2D'],
  ['relight', 'TEXTURE_3D'],
  ['maskRelights', 'TEXTURE_3D'],
  ['subjects', 'TEXTURE_2D'],
] as const

/** On the graphics card; `undefined` where there is no WebGL 2 or something is too large or too many for it. */
function hardPainter(image: Source): Painter | undefined {
  const card = document.createElement('canvas')
  // Some phones show a canvas of WebGL black that reads right, so what is shown is a copy.
  const canvas = document.createElement('canvas')
  const { width, height } = sizeOf(image)
  const gl = card.getContext('webgl2', { alpha: false, antialias: false, depth: false })
  const context = canvas.getContext('2d', { alpha: false })
  if (!gl || !context || Math.max(width, height) > Number(gl.getParameter(gl.MAX_TEXTURE_SIZE))) return undefined
  if (TEXTURES.length > Number(gl.getParameter(gl.MAX_TEXTURE_IMAGE_UNITS))) return undefined
  const program = programOf(gl)
  if (!program) return undefined
  gl.useProgram(program)
  for (const [unit, [name, target]] of TEXTURES.entries()) {
    gl.uniform1i(gl.getUniformLocation(program, name), unit)
    gl.activeTexture(gl.TEXTURE0 + unit)
    gl.bindTexture(gl[target], gl.createTexture())
    gl.texParameteri(gl[target], gl.TEXTURE_MIN_FILTER, gl.NEAREST)
    gl.texParameteri(gl[target], gl.TEXTURE_MAG_FILTER, gl.NEAREST)
    gl.texParameteri(gl[target], gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
    gl.texParameteri(gl[target], gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
  }
  const [
    wholePlace,
    evenPlace,
    amountsPlace,
    hazePlace,
    masksPlace,
    rangesPlace,
    invertedPlace,
    addedPlace,
    isTintedPlace,
    tintedPlace,
    isLitPlace,
    relitPlace,
    ofSubjectPlace,
    subjectCountPlace,
    ofSecondPlace,
  ] = [
    'whole',
    'even',
    'amounts',
    'haze',
    'masks',
    'ranges',
    'inverted',
    'added',
    'isTinted',
    'tinted',
    'isLit',
    'relit',
    'ofSubject',
    'subjectCount',
    'ofSecond',
  ].map((name) => gl.getUniformLocation(program, name))
  const space = spaceOf(image)
  gl.uniform3fv(gl.getUniformLocation(program, 'luminance'), LUMINANCE[space])
  gl.uniform1i(gl.getUniformLocation(program, 'isWide'), space === 'srgb' ? 0 : 1)
  let taken: Source = image
  let area = WHOLE
  let probe: ImageData | undefined
  let checked: string | undefined
  const take = ({ picture, area: place }: Piece) => {
    const whole = wholeAround(sizeOf(picture), place)
    for (const each of [card, canvas]) Object.assign(each, sizeOf(picture))
    gl.viewport(0, 0, card.width, card.height)
    gl.activeTexture(gl.TEXTURE0)
    if (space === 'srgb') gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, picture)
    else {
      // Given the canvas itself, the browser would turn its colours into sRGB.
      const { width: across, height: down, data } = allOf(picture, space) ?? new ImageData(1, 1)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, across, down, 0, gl.RGBA, gl.UNSIGNED_BYTE, data)
    }
    gl.uniform4f(wholePlace, whole.left, whole.top, whole.width, whole.height)
    taken = picture
    area = place
    probe = undefined
    checked = undefined
  }
  take(pieceOf(image))
  let hasLight = false
  const bringLight = () => {
    const map = lightOf(image)
    if (!map) return
    gl.activeTexture(gl.TEXTURE3)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB32F, map.width, map.height, 0, gl.RGB, gl.FLOAT, map.cells)
    hasLight = true
  }
  let hasDetail = false
  const bringDetail = () => {
    const map = mapsOf(image).detail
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
  let hasBrightness = false
  const bringBrightness = () => {
    const map = mapsOf(image).brightness
    if (!map) return
    gl.activeTexture(gl.TEXTURE8)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RG32F, map.width, map.height, 0, gl.RG, gl.FLOAT, map.cells)
    hasBrightness = true
  }
  let hasTints = false
  const bringTints = () => {
    const map = mapsOf(image).tints
    if (!map) return
    const { width: across, height: down, cells } = map
    const half = (from: number) => cells.filter((_, index) => (index % TINT_CHANNELS) >> 2 === from)
    gl.activeTexture(gl.TEXTURE9)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, across, 2 * down, 0, gl.RGBA, gl.FLOAT, joined([half(0), half(1)]))
    hasTints = true
  }
  let brought: readonly SubjectMap[] = []
  const bringSubjects = (maps: readonly SubjectMap[]) => {
    // They are of the same picture, so they have the same size.
    const [{ width: across, height: down }] = maps
    const cells = joined(maps.map((map) => map.cells))
    gl.activeTexture(gl.TEXTURE13)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA32F, across, maps.length * down, 0, gl.RGBA, gl.FLOAT, cells)
    brought = maps
  }
  let lit: Source | undefined
  const bringSensor = (picture: Source) => {
    gl.activeTexture(gl.TEXTURE10)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, picture)
    lit = picture
  }
  /** The tables of the masks, all in one texture. */
  const bringTables = (tables: readonly (Table | undefined)[]) => {
    const size = tables.find((table) => table)?.size
    if (size === undefined) return
    // Not all of them in a row: some cards have no more than 256 steps along a side.
    gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGB32F, 2 * size, size, (size * MAX_MASKS) / 2, 0, gl.RGB, gl.FLOAT, null)
    for (const [index, table] of tables.entries()) {
      if (!table) continue
      const [left, front] = [size * (index % 2), size * Math.floor(index / 2)]
      gl.texSubImage3D(gl.TEXTURE_3D, 0, left, 0, front, size, size, size, gl.RGB, gl.FLOAT, table.values)
    }
  }
  const bringMasks = ({ layers, coverage }: MaskLayers) => {
    const { width: across, height: down } = coverage
    const planes = [...coverage.planes, ...(coverage.ofSubject ?? [])]
    gl.activeTexture(gl.TEXTURE6)
    bringTables(layers.map(({ table }) => table))
    gl.activeTexture(gl.TEXTURE12)
    bringTables(layers.map(({ relight }) => relight))
    gl.activeTexture(gl.TEXTURE7)
    const array = gl.TEXTURE_2D_ARRAY
    gl.texImage3D(array, 0, gl.RGBA8, across, down, planes.length, 0, gl.RGBA, gl.UNSIGNED_BYTE, null)
    for (const [index, cells] of planes.entries()) {
      gl.texSubImage3D(array, 0, 0, 0, index, across, down, 1, gl.RGBA, gl.UNSIGNED_BYTE, cells)
    }
    gl.uniform1i(ofSubjectPlace, coverage.ofSubject ? coverage.planes.length : 0)
    const ends = layers.flatMap(({ range }) => {
      if (!range) return [0, 1]
      return hasBrightness ? [range.low / 100, range.high / 100] : NOWHERE
    })
    gl.uniform2fv(rangesPlace, ends)
    // One whose map is not there leaves nothing, inverted or not.
    const inverts = layers.flatMap(({ range, color }) => [
      hasBrightness && range?.inverted,
      hasTints && color?.inverted,
    ])
    gl.uniform2fv(
      invertedPlace,
      inverts.map((is) => (is ? 1 : 0)),
    )
    const isTinted = layers.some(({ color }) => color)
    gl.uniform1i(isTintedPlace, isTinted ? 1 : 0)
    if (isTinted) {
      const rows = layers.flatMap(({ color }) => (color ? (hasTints ? rowsOf(color).flat() : COLOURLESS) : UNTINTED))
      gl.uniform3fv(tintedPlace, rows)
    }
    gl.uniform4fv(
      addedPlace,
      layers.flatMap(({ more }) => vectorOf(more, hasDetail)),
    )
  }
  /** Whether the card left nothing but black of a photo that is none, as a failing one does without an error. */
  const failed = (lut: Lut) => {
    probe ??= smallPicture(taken, PROBE_PIXELS)
    const drawn = pixelsOfCanvas(shrunk(canvas, PROBE_PIXELS))
    if (!probe || !drawn || !isBlack(drawn.data)) return false
    const { width: across, height: down } = probe
    const wanted = { data: new Uint8ClampedArray(probe.data), width: across, height: down }
    drawPicture(lut, wanted, { sensor: sensorOf(lut, wholeAround(probe, area)) })
    return !isBlack(wanted.data, NEARLY_BLACK)
  }
  return {
    canvas,
    take,
    draw: (lut) => {
      const { local, masks, size, shaper, values, relight, light } = lut
      if (needsLight(lut) && !hasLight) bringLight()
      if (needsDetail(lut) && !hasDetail) bringDetail()
      if (needsBrightness(lut) && !hasBrightness) bringBrightness()
      if (needsTints(lut) && !hasTints) bringTints()
      gl.uniform1f(evenPlace, hasLight && local ? local.even : 0)
      gl.uniform4fv(amountsPlace, local ? vectorOf(local, hasDetail) : [0, 0, 0, 0])
      if (masks) bringMasks(masks)
      const subjects = subjectsFor(lut)
      const isBrought = subjects.length === brought.length && subjects.every((map, index) => map === brought[index])
      if (subjects.length > 0 && !isBrought) bringSubjects(subjects)
      gl.uniform1i(subjectCountPlace, subjects.length)
      const places = subjectPlaces(lut)
      const ofSecond = Array.from({ length: MAX_MASKS }, (_, index) => (places[index] === 1 ? 1 : 0))
      gl.uniform4fv(ofSecondPlace, ofSecond)
      gl.uniform1i(masksPlace, masks?.layers.length ?? 0)
      if (light && lit !== light) bringSensor(light)
      const layers = masks?.layers ?? []
      const relights = Array.from({ length: 1 + MAX_MASKS }, (_, row) =>
        row === 0 ? relight : layers[row - 1]?.relight,
      )
      gl.uniform1i(isLitPlace, light ? 1 : 0)
      gl.uniform1iv(
        relitPlace,
        relights.map((table) => (table ? 1 : 0)),
      )
      const own = [shaper, ...layers.map(({ table }) => table.shaper)]
      const level = new Float32Array(shaper.length)
      const shapers = light
        ? [
            ...Array.from({ length: 1 + MAX_MASKS }, (_, row) => own[row] ?? level),
            ...relights.map((table) => table?.shaper ?? level),
          ]
        : own
      gl.activeTexture(gl.TEXTURE1)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32F, shaper.length, shapers.length, 0, gl.RED, gl.FLOAT, joined(shapers))
      gl.activeTexture(gl.TEXTURE2)
      gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGB32F, size, size, size, 0, gl.RGB, gl.FLOAT, values)
      if (relight) {
        gl.activeTexture(gl.TEXTURE11)
        const side = relight.size
        gl.texImage3D(gl.TEXTURE_3D, 0, gl.RGB32F, side, side, side, 0, gl.RGB, gl.FLOAT, relight.values)
      }
      gl.drawArrays(gl.TRIANGLES, 0, 3)
      context.drawImage(card, 0, 0)
      if (gl.isContextLost()) return false
      // Reading takes time, so it is only done when something other than the values has changed.
      const kind = [size, hasLight, hasDetail, masks !== undefined, light !== undefined, subjects.length].join()
      if (kind !== checked && failed(lut)) return false
      checked = kind
      return true
    },
    // The browser allows only a few contexts at a time and would take one from another canvas.
    dispose: () => gl.getExtension('WEBGL_lose_context')?.loseContext(),
  }
}

/** The ends of a brightness range that leaves nothing of a mask. */
const NOWHERE = [2, 2]
/** The rows of a colour range that leaves everything of a mask, and those of one that leaves nothing. */
const UNTINTED = [0, 0, 0, 0, 0, 0]
const COLOURLESS = [0, 0, 2, 0, 0, 0]

/** The amounts as the shader takes them, those that need the detail of the photo only once that is there. */
const vectorOf = ({ texture, clarity, dehaze, exposure }: Amounts, hasDetail: boolean): number[] =>
  hasDetail ? [texture, clarity, dehaze, exposure] : [0, 0, 0, exposure]

function joined(rows: readonly Float32Array[]): Float32Array<ArrayBuffer> {
  const all = new Float32Array(rows.reduce((length, row) => length + row.length, 0))
  let start = 0
  for (const row of rows) {
    all.set(row, start)
    start += row.length
  }
  return all
}

/** Whether no channel of the pixels is above `most`. */
export const isBlack = (data: Uint8ClampedArray, most = 0): boolean =>
  data.every((value, index) => index % 4 === 3 || value <= most)

/** A photo in at most `pixels` pixels. */
export function shrunk(image: Source, pixels: number, space?: Space): HTMLCanvasElement {
  const { width, height } = sizeOf(image)
  const scale = Math.min(1, Math.sqrt(pixels / (width * height)))
  return scaled(image, { width, height }, scale, { colorSpace: space })
}

export const sizeOf = (image: Source): Size =>
  image instanceof HTMLImageElement
    ? { width: image.naturalWidth, height: image.naturalHeight }
    : { width: image.width, height: image.height }

const scaled = (
  source: CanvasImageSource,
  { width, height }: Size,
  scale: number,
  settings?: CanvasRenderingContext2DSettings,
): HTMLCanvasElement =>
  drawnIn(
    source,
    { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) },
    settings,
  )

/** A copy in just so many pixels, which are to be read. */
export function drawnIn(
  source: CanvasImageSource,
  { width, height }: Size,
  settings: CanvasRenderingContext2DSettings = {},
): HTMLCanvasElement {
  const canvas = document.createElement('canvas')
  canvas.width = width
  canvas.height = height
  const context = canvas.getContext('2d', { ...settings, willReadFrequently: true })
  if (context) {
    context.imageSmoothingQuality = 'high'
    context.drawImage(source, 0, 0, width, height)
  }
  return canvas
}

/** A photo in just so many pixels, as numbers of the space it is drawn in. */
export function pictureIn(image: Source, size: Size): ImageData | undefined {
  const settings = { colorSpace: spaceOf(image) }
  return pixelsOfCanvas(drawnIn(image, size, settings), settings)
}

/** A part of a photo as it is, as numbers of the space it is drawn in; that of a file has to be told. */
export function partOf(
  image: Source,
  { left, top, width, height }: Rect,
  colorSpace = spaceOf(image),
): ImageData | undefined {
  const canvas = document.createElement('canvas')
  canvas.width = width
  canvas.height = height
  const settings = { colorSpace }
  canvas.getContext('2d', { ...settings, willReadFrequently: true })?.drawImage(image, -left, -top)
  return pixelsOfCanvas(canvas, settings)
}

/** A photo in at most `pixels` pixels to work on without the graphics card, as numbers of the space it is drawn in. */
export const smallPicture = (image: Source, pixels: number, space = spaceOf(image)): ImageData | undefined =>
  pixelsOfCanvas(shrunk(image, pixels, space), { colorSpace: space })

/** All of a picture, as numbers of the space the photo is drawn in that it belongs to. */
const allOf = (source: Source, space = spaceOf(source)) =>
  source instanceof HTMLImageElement ? smallPicture(source, Infinity) : pixelsOfCanvas(source, { colorSpace: space })

/** A picture to be shown as it is beside those that a painter draws, which are in sRGB. */
export const inSrgb = (canvas: HTMLCanvasElement): HTMLCanvasElement =>
  spaceOf(canvas) === 'srgb' ? canvas : drawnIn(canvas, canvas)

const pixelsOfCanvas = (canvas: HTMLCanvasElement, settings?: ImageDataSettings) =>
  canvas.getContext('2d')?.getImageData(0, 0, canvas.width, canvas.height, settings)

/** What the crop of `draft` leaves of the photo in `source`, its longer side `side` pixels long. */
export const cut = (
  source: Source,
  draft: Draft,
  size: Size,
  side: number,
  settings?: CanvasRenderingContext2DSettings,
): HTMLCanvasElement | undefined => cutOut(pieceOf(source), draft, size, cropOf(draft, size), side, settings)

/** The same for any `crop`, as far as a piece of the photo has it. */
export function cutOut(
  piece: Piece,
  draft: Draft,
  size: Size,
  crop: Rect,
  side: number,
  settings: CanvasRenderingContext2DSettings = {},
): HTMLCanvasElement | undefined {
  const scale = side / Math.max(crop.width, crop.height)
  const canvas = document.createElement('canvas')
  canvas.width = Math.max(1, Math.round(crop.width * scale))
  canvas.height = Math.max(1, Math.round(crop.height * scale))
  const context = canvas.getContext('2d', settings)
  if (!context) return undefined
  if (isTilted(draft)) {
    warpCut(piece, draft, size, crop, context, settings)
    return canvas
  }
  context.imageSmoothingQuality = 'high'
  context.translate(-crop.left * scale, -crop.top * scale)
  context.transform(...photoMatrix(draft, size, scale))
  const { picture, area } = piece
  const [across, down] = [size.width * scale, size.height * scale]
  context.drawImage(picture, area.left * across, area.top * down, area.width * across, area.height * down)
  return canvas
}

/** Fills a canvas with what a crop leaves of a photo with a perspective. */
function warpCut(
  { picture, area }: Piece,
  draft: Draft,
  size: Size,
  crop: Rect,
  context: CanvasRenderingContext2D,
  settings: CanvasRenderingContext2DSettings,
): void {
  const { width, height } = context.canvas
  const natural = sizeOf(picture)
  /** From the pixels of the canvas to those of the piece in `across` x `down` pixels. */
  const backTo = (across: number, down: number) => {
    const toFrame = affine(crop.width / width, 0, 0, crop.height / height, crop.left, crop.top)
    const whole = wholeAround({ width: across, height: down }, area)
    const toPixels = affine(whole.width / size.width, 0, 0, whole.height / size.height, -whole.left, -whole.top)
    return followedBy(followedBy(toFrame, wayBackOf(draft, size)), toPixels)
  }
  const back = backTo(natural.width, natural.height)
  const met = [0, width].flatMap((x) => [0, height].map((y) => enlargement(back, { x, y })))
  // Shrinking is what the browser does best, so what is left to do is little anywhere.
  const first = scaled(picture, natural, Math.min(1, 1 / Math.min(...met)), settings)
  const levels = [first]
  const most = Math.max(...met) * (first.width / natural.width)
  while (levels.length - 1 < halvings(most)) levels.push(scaled(first, first, 0.5 ** levels.length, settings))
  const pictures = levels.map((level) => pixelsOfCanvas(level)).filter((picture) => picture !== undefined)
  if (pictures.length < levels.length) return
  const target = context.createImageData(width, height)
  warp(pictures, backTo(first.width, first.height), target)
  context.putImageData(target, 0, 0)
}

/** A picture as it was loaded, or one that was made here. */
export type Source = HTMLImageElement | HTMLCanvasElement

/** The maps of what photos and previews are drawn from, once they are found. */
const photoMaps = new WeakMap<Source, Partial<PhotoMaps>>()
const requested = new WeakMap<Source, Map<MapKind, Promise<void>>>()

/** Finds a map of a picture, which a painter of it and {@link paintCut} need for some tables. */
export function findMap(source: Source, kind: MapKind): Promise<void> {
  const requests = requested.get(source) ?? new Map<MapKind, Promise<void>>()
  requested.set(source, requests)
  const known = requests.get(kind)
  if (known) return known
  const find = async () => {
    const picture = allOf(source)
    const maps = picture && (await requestMap(kind, picture))
    if (maps) photoMaps.set(source, { ...mapsOf(source), ...maps })
  }
  const request = find()
  requests.set(kind, request)
  return request
}

/** What was found of a picture so far. */
export const mapsOf = (source: Source): Partial<PhotoMaps> => photoMaps.get(source) ?? {}

const subjectMaps = new WeakMap<Source, Map<string, Promise<SubjectMap>>>()

/** Finds where the subject of a photo is in a picture of it, by its `map`. Fails when that cannot be loaded. */
export function findSubject(source: Source, assetId: string, map: string): Promise<SubjectMap> {
  const known = subjectMaps.get(source) ?? new Map<string, Promise<SubjectMap>>()
  subjectMaps.set(source, known)
  const find = async () => {
    const subject = await loadSubject(assetId, map)
    const picture = allOf(source)
    const found = picture && (await requestMap(subject, picture)).subject
    if (!found) throw new Error('the picture of the photo cannot be read')
    return found
  }
  const finding = known.get(map) ?? find()
  known.set(map, finding)
  finding.catch(() => known.get(map) === finding && known.delete(map))
  return finding
}

/** The table with what it needs of a picture of the photo. Fails when the map of a subject cannot be loaded. */
export async function withMaps(source: Source, lut: Lut, assetId: string): Promise<Lut> {
  const [subjects] = await Promise.all([
    Promise.all(subjectsIn(lut).map(async (map) => [map, await findSubject(source, assetId, map)] as const)),
    needsDetail(lut) && findMap(source, 'detail'),
    needsBrightness(lut) && findMap(source, 'brightness'),
    needsTints(lut) && findMap(source, 'tints'),
  ])
  return subjects.length > 0 ? { ...lut, subjects: new Map(subjects) } : lut
}

/** The light of what photos and previews are drawn from. */
const lightMaps = new WeakMap<Source, LightMap>()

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
  if (!picture) return
  paint(canvas, picture, (drawn) => {
    if (lut && !whole) drawPicture(lut, drawn)
    finish(drawn, draft.adjustments ?? {})
  })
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
  paint(canvas, picture, (drawn) => drawPicture(lut, drawn, mapsFor(source, lut, drawn)))
  return canvas
}

const mapsFor = (source: Source, lut: Lut, whole: Size = sizeOf(source)): Maps => ({
  sensor: sensorOf(lut, whole),
  light: needsLight(lut) ? lightOf(source) : undefined,
  ...mapsOf(source),
})

/** Coded light in the sizes it was needed in. */
const lights = new WeakMap<Source, Map<string, ImageData>>()

/** The coded light that a table needs, no larger than a photo in so many pixels has use for. */
export function sensorOf({ light }: Lut, whole: Size): ImageData | undefined {
  if (!light) return undefined
  const natural = sizeOf(light)
  const scale = Math.min(1, whole.width / natural.width)
  const size = { width: Math.round(natural.width * scale), height: Math.max(1, Math.round(natural.height * scale)) }
  const known = lights.get(light) ?? new Map<string, ImageData>()
  lights.set(light, known)
  const key = `${size.width}`
  const picture = known.get(key) ?? pictureIn(light, size)
  if (picture) known.set(key, picture)
  return picture
}

function lightOf(source: Source): LightMap | undefined {
  const picture = lightMaps.has(source) ? undefined : allOf(source)
  if (picture) lightMaps.set(source, lightMap(picture))
  return lightMaps.get(source)
}

/** Draws a picture into a canvas, which takes the picture's size, as `change` leaves it. */
function paint(canvas: HTMLCanvasElement, picture: ImageData, change: (drawn: ImageData) => void): void {
  const { width, height, colorSpace } = picture
  const drawn = new ImageData(new Uint8ClampedArray(picture.data), width, height, { colorSpace })
  change(drawn)
  canvas.width = width
  canvas.height = height
  canvas.getContext('2d')?.putImageData(drawn, 0, 0)
}

function softPainter(image: Source): Painter | undefined {
  const shrink = ({ picture, area }: Piece) => {
    const small = smallPicture(picture, SOFT_PIXELS, spaceOf(image))
    return small && { picture: small, whole: wholeAround(small, area) }
  }
  let taken = shrink(pieceOf(image))
  if (!taken) return undefined
  const canvas = document.createElement('canvas')
  return {
    canvas,
    take: (next) => {
      taken = shrink(next)
    },
    draw: (lut) => {
      const { picture, whole } = taken ?? {}
      if (picture) paint(canvas, picture, (drawn) => drawPicture(lut, drawn, mapsFor(image, lut, whole), whole))
      return true
    },
    dispose: () => {},
  }
}
