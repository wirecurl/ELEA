import { MASK_SIDE } from './brightness'
import {
  between,
  type Cells,
  cellsOf,
  followed,
  FOLLOWED,
  LEVELS,
  means,
  mixRow,
  type Pixels,
  type Values,
} from './grid'
import { clamp } from './space'

/*
 * Where the subject of a photo is, for the masks that are of it. Why and how is told in the crate `elea-color`
 * (`subject.rs`), which this follows and whose `mask-cases.json` it is tested against.
 */

/** The most cells along the longer side of a map that was found. */
const MOST = 1024
/** The longer side of the grid the coefficients are worked out on. */
const SIDE = 512
const EDGES = 170
const FLAT = 0.0001
/** So close to nothing and to all, a place is that. */
export const NEARLY = 0.1
/** How far the sides of a map may be off, as parts of them, to be those of a photo of the same shape. */
const SAME_SHAPE = 0.01

/** Where a subject was found: how much of each cell it is, 0 to 255, for a photo as its file is displayed. */
export interface Subject extends Cells {
  cells: Uint8Array<ArrayBuffer>
}

/** Where the subject is in a photo of any size. */
export interface SubjectMap extends Cells {
  /** What the roots of the light of a pixel are multiplied with, and what is added. */
  cells: Values
  /** How much of each cell of a coverage it is, 0 to 255. */
  parts: Uint8Array<ArrayBuffer>
}

/** Whether a map may have this many cells across and down. */
export const isSubjectSize = ({ width, height }: Cells): boolean =>
  [width, height].every((side) => side >= 1 && side <= MOST)

/** How much of a subject there is in the cells of a photo that are `size` across and down, 0 to 1. */
export function subjectIn(subject: Subject, size: Cells): Values {
  const scale = Math.max(subject.width, subject.height) / Math.max(size.width, size.height)
  /** How many of the cells it covers. Of a photo of another shape it leaves the end out, as the other shapes of masks do. */
  const covered = (own: number, cells: number) => {
    // A side of both may have been rounded by a cell.
    const rounded = Math.max(scale + 1, own * SAME_SHAPE)
    return Math.abs(own - cells * scale) <= rounded ? cells : Math.max(Math.round(own / scale), 1)
  }
  const [width, height] = [covered(subject.width, size.width), covered(subject.height, size.height)]
  const columns = between(width, subject.width, 0, Math.min(width, size.width))
  const parts = new Float32Array(size.width * size.height)
  const line = new Float64Array(subject.width)
  for (const [row, place] of between(height, subject.height, 0, Math.min(height, size.height)).entries()) {
    mixRow(line, subject.cells, place)
    for (const [column, { first, second, part }] of columns.entries()) {
      parts[row * size.width + column] = (line[first] + (line[second] - line[first]) * part) / 255
    }
  }
  return parts
}

/** Carries where a subject was found to the edges of a photo. */
export function subjectMap(picture: Pixels, subject: Subject): SubjectMap {
  const { data } = picture
  const shown = cellsOf(picture, MASK_SIDE)
  const fine = means(picture, shown, 3, (pixel, channel) => LEVELS[data[4 * pixel + channel]])
  const size = cellsOf(shown, SIDE)
  const light = means(shown, size, 3, (cell, channel) => fine[3 * cell + channel])
  const guides = [0, 1, 2].map((channel) =>
    Float32Array.from({ length: size.width * size.height }, (_, cell) => Math.sqrt(light[3 * cell + channel])),
  )
  const radius = Math.max(Math.floor(Math.max(size.width, size.height) / EDGES), 1)
  const cells = followed(guides, [subjectIn(subject, size)], size.width, radius, FLAT)
  return { ...size, cells, parts: partsIn({ ...size, cells }, fine, shown) }
}

/** The same in the cells of a coverage, whose light is `fine`. */
function partsIn(map: Cells & { cells: Values }, fine: Values, shown: Cells): Uint8Array<ArrayBuffer> {
  const parts = new Uint8Array(shown.width * shown.height)
  const columns = between(shown.width, map.width)
  const line = new Float64Array(FOLLOWED * map.width)
  for (const [row, place] of between(shown.height, map.height).entries()) {
    mixRow(line, map.cells, place)
    for (const [column, { first, second, part }] of columns.entries()) {
      const at = (channel: number) => {
        const before = line[FOLLOWED * first + channel]
        return before + (line[FOLLOWED * second + channel] - before) * part
      }
      const cell = row * shown.width + column
      const [red, green, blue] = [fine[3 * cell], fine[3 * cell + 1], fine[3 * cell + 2]].map(Math.sqrt)
      parts[cell] = 255 * partOf(at(0) * red + at(1) * green + at(2) * blue + at(3)) + 0.5
    }
  }
  return parts
}

/** How much of the subject a pixel is, by what its light and the map around it make. */
export const partOf = (made: number): number => clamp((made - NEARLY) / (1 - 2 * NEARLY))
