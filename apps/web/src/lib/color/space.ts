/*
 * What light and colour settings do to a pixel is defined in the crate `elea-color`, whose files these follow and whose
 * `cases.json` they are tested against.
 */

export type Rgb = readonly [number, number, number]
export type Matrix = readonly [Rgb, Rgb, Rgb]

/** The space the numbers of a picture are in, by the names canvases have for them. */
export type Space = PredefinedColorSpace

const SRGB_TO_WORKING: Matrix = [
  [0.5292769776226116, 0.33015450197849283, 0.14056852039889559],
  [0.09836585954044917, 0.8734707129069619, 0.028163427552589004],
  [0.016875340921386844, 0.11765941425612084, 0.8654652448224923],
]
const P3_TO_WORKING: Matrix = [
  [0.6316869193403589, 0.21393038569465722, 0.1543826949649839],
  [0.08320371426648458, 0.8858651367630243, 0.03093114897049121],
  [-0.0012727345647388125, 0.05075510433665736, 0.9505176302280814],
]
export const TO_WORKING: Record<Space, Matrix> = { srgb: SRGB_TO_WORKING, 'display-p3': P3_TO_WORKING }
/** To the cones of the Bradford transform, each 1 for white. */
export const WORKING_TO_CONES: Matrix = [
  [0.7937058636523018, 0.3117656515639921, -0.10547151521629387],
  [-0.10277512536878752, 1.0959948418086993, 0.006780283560088161],
  [0.013805083772210208, -0.05314611970384105, 1.0393410359316309],
]
/** The light each channel adds. */
const WORKING_LUMINANCE: Rgb = [0.268321843578572, 0.7151152566617912, 0.016562899759636852]
export const LUMINANCE: Record<Space, Rgb> = {
  srgb: [0.21263900587151036, 0.7151686787677559, 0.07219231536073371],
  'display-p3': [0.22897456406974884, 0.6917385218365062, 0.079286914093745],
}

export const dot = (a: Rgb, b: Rgb): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]

export const luminance = (working: Rgb): number => dot(WORKING_LUMINANCE, working)

export const apply = (matrix: Matrix, color: Rgb): Rgb => [
  dot(matrix[0], color),
  dot(matrix[1], color),
  dot(matrix[2], color),
]

/** `after` applied to what `before` makes. */
export function product(after: Matrix, before: Matrix): Matrix {
  const row = (line: Rgb): Rgb => [
    dot(line, [before[0][0], before[1][0], before[2][0]]),
    dot(line, [before[0][1], before[1][1], before[2][1]]),
    dot(line, [before[0][2], before[1][2], before[2][2]]),
  ]
  return [row(after[0]), row(after[1]), row(after[2])]
}

/** Of a matrix that has an inverse, as all of these do. */
export function inverse(m: Matrix): Matrix {
  const minor = (r0: number, c0: number, r1: number, c1: number) => m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
  const determinant = m[0][0] * minor(1, 1, 2, 2) - m[0][1] * minor(1, 0, 2, 2) + m[0][2] * minor(1, 0, 2, 1)
  const row = (a: number, b: number, c: number): Rgb => [a / determinant, b / determinant, c / determinant]
  return [
    row(minor(1, 1, 2, 2), -minor(0, 1, 2, 2), minor(0, 1, 1, 2)),
    row(-minor(1, 0, 2, 2), minor(0, 0, 2, 2), -minor(0, 0, 1, 2)),
    row(minor(1, 0, 2, 1), -minor(0, 0, 2, 1), minor(0, 0, 1, 1)),
  ]
}

/** Leads linear light of Display P3 to that of sRGB, where what is below 0 or above 1 cannot be shown. */
export const P3_TO_SRGB = product(inverse(SRGB_TO_WORKING), P3_TO_WORKING)

/** From linear light of 0 or more. */
export const encode = (light: number): number =>
  light <= 0.0031308 ? light * 12.92 : 1.055 * light ** (1 / 2.4) - 0.055

export const decode = (encoded: number): number =>
  encoded <= 0.04045 ? encoded / 12.92 : ((encoded + 0.055) / 1.055) ** 2.4

export const clamp = (value: number): number => Math.min(Math.max(value, 0), 1)

export const notNegative = ([red, green, blue]: Rgb): Rgb => [Math.max(red, 0), Math.max(green, 0), Math.max(blue, 0)]

/**
 * The part of the way from the grey of the same brightness to a colour, in linear light of a space, at which that can
 * still show it, with that grey: 1 when it shows the colour itself.
 */
export function reach(space: Space, color: Rgb): readonly [part: number, grey: number] {
  const grey = clamp(dot(LUMINANCE[space], color))
  let part = 1
  for (const channel of color) {
    if (channel > 1) part = Math.min(part, (1 - grey) / (channel - grey))
    else if (channel < 0) part = Math.min(part, grey / (grey - channel))
  }
  return [part, grey]
}

/** A colour moved towards `grey` by `part`, within what can be shown. */
export const drawnIn = ([red, green, blue]: Rgb, part: number, grey: number): Rgb => [
  clamp(grey + part * (red - grey)),
  clamp(grey + part * (green - grey)),
  clamp(grey + part * (blue - grey)),
]
