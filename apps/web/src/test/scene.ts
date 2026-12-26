import type { Adjustments, Mask } from '@/lib/api/schema.gen'
import type { Cells, Pixels } from '@/lib/color/grid'
import { type Lut, LUT_SIZE } from '@/lib/color/lut'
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

export const colorAt = ({ data, width }: Pixels, [column, row]: number[]): number[] => {
  const start = 4 * (row * width + column)
  return [...data.slice(start, start + 3)]
}

/** The largest difference between two colours, 0 to 255. */
export const apart = (a: number[], b: number[]) => Math.max(...a.map((channel, index) => Math.abs(channel - b[index])))

/** The table of light and colour, and what the masks need for a photo of the size of `photo`. */
export function lutOf(adjustments: Adjustments, masks: Mask[] = [], photo: Cells = { width: 1, height: 1 }): Lut {
  const lut = tableMaker()({ adjustments, masks }, LUT_SIZE, photo)
  if (!lut) throw new Error('there is no look')
  return lut
}
