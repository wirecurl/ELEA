import type { Adjustments, Mask } from '@/lib/api/schema.gen'
import type { Cells, Pixels } from '@/lib/color/grid'
import { type Lut, LUT_SIZE } from '@/lib/color/lut'
import { apply, decode, encode, inverse, product, type Space, TO_WORKING } from '@/lib/color/space'
import { type Subject, type SubjectMap } from '@/lib/color/subject'
import { tableMaker } from '@/lib/color/tables'

/** A picture made of fields in two colours by turns, as the shared cases of `elea-color` describe it. */
export interface Scene {
  field: number
  width: number
  height: number
  areas: { left: number; top: number; width: number; height: number; colors: number[][] }[]
}

/** The scene with each of its pixels `scale` times across and down. */
export function pictureOf(scene: Scene, scale = 1): Pixels {
  const [width, height] = [scene.width * scale, scene.height * scale]
  const data = new Uint8ClampedArray(4 * width * height).fill(255)
  for (let index = 0; index < width * height; index += 1) {
    const [column, row] = [Math.floor((index % width) / scale), Math.floor(index / width / scale)]
    const area = scene.areas.findLast(
      ({ left, top, width: across, height: down }) =>
        column >= left && column < left + across && row >= top && row < top + down,
    )
    const field = Math.floor(column / scene.field) + Math.floor(row / scene.field)
    if (area) data.set(area.colors[field % 2], 4 * index)
  }
  return { data, width, height }
}

/** A map of a subject as those cases tell it: areas that are so much of it, later ones over earlier ones. */
export function subjectOf({ width, height, areas }: Cells & { areas: number[][] }): Subject {
  const cells = Uint8Array.from({ length: width * height }, (_, cell) => {
    const [column, row] = [cell % width, Math.floor(cell / width)]
    const area = areas.findLast(
      ([left, top, across, down]) => column >= left && column < left + across && row >= top && row < top + down,
    )
    return area?.[4] ?? 0
  })
  return { width, height, cells }
}

export const colorAt = ({ data, width }: Pixels, [column, row]: number[]): number[] => {
  const start = 4 * (row * width + column)
  return [...data.slice(start, start + 3)]
}

/** The largest difference between two colours, 0 to 255. */
export const apart = (a: number[], b: number[]) => Math.max(...a.map((channel, index) => Math.abs(channel - b[index])))

const SRGB_TO_P3 = product(inverse(TO_WORKING['display-p3']), TO_WORKING.srgb)

/** The same colours in the numbers of Display P3, which holds all of sRGB. */
export function inDisplayP3({ data, width, height }: Pixels): Pixels {
  const wide = data.slice()
  for (let index = 0; index < data.length; index += 4) {
    const light = [data[index], data[index + 1], data[index + 2]].map((level) => decode(level / 255))
    const [red, green, blue] = apply(SRGB_TO_P3, [light[0], light[1], light[2]])
    wide.set([255 * encode(red), 255 * encode(green), 255 * encode(blue)], index)
  }
  return { data: wide, width, height, colorSpace: 'display-p3' }
}

/** The table of light and colour, and what the masks need for a photo of the size of `photo`. */
export function lutOf(
  adjustments: Adjustments,
  masks: Mask[] = [],
  photo: Cells = { width: 1, height: 1 },
  space: Space = 'srgb',
  subjects?: Record<string, SubjectMap>,
): Lut {
  const lut = tableMaker()({ adjustments, masks }, LUT_SIZE, photo, space)
  if (!lut) throw new Error('there is no look')
  return subjects ? { ...lut, subjects: new Map(Object.entries(subjects)) } : lut
}
