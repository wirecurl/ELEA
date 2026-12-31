import { vi } from 'vitest'

import type { Pixels } from '@/lib/color/grid'

type Place = [left: number, top: number, width: number, height: number]

/** Has canvases, which are none in happy-dom, keep their pixels. They copy, but neither scale nor know of colours. */
export function keepPixels(): void {
  const contexts = new WeakMap<HTMLCanvasElement, object>()
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(function (this: HTMLCanvasElement) {
    const context = contexts.get(this) ?? contextOf(this)
    contexts.set(this, context)
    return context as never
  })
}

export function canvasOf(pixels: Pixels): HTMLCanvasElement {
  const canvas = Object.assign(document.createElement('canvas'), { width: pixels.width, height: pixels.height })
  canvas.getContext('2d')?.putImageData(new ImageData(pixels.data.slice(), pixels.width, pixels.height), 0, 0)
  return canvas
}

function contextOf({ width, height }: HTMLCanvasElement) {
  const kept = new Uint8ClampedArray(4 * width * height)
  const getImageData = (...[left, top, across, down]: Place) => {
    const read = new ImageData(across, down)
    for (let row = 0; row < down; row += 1) {
      const start = 4 * ((top + row) * width + left)
      read.data.set(kept.subarray(start, start + 4 * across), 4 * row * across)
    }
    return read
  }
  const putImageData = ({ data, width: across, height: down }: ImageData, left: number, top: number) => {
    for (let row = 0; row < down; row += 1) {
      const start = 4 * row * across
      kept.set(data.subarray(start, start + 4 * across), 4 * ((top + row) * width + left))
    }
  }
  const drawImage = (source: HTMLCanvasElement, ...places: number[]) => {
    const [left, top, across, down, toLeft = 0, toTop = 0] = places.length > 4 ? places : [0, 0, width, height]
    const read = source.getContext('2d')?.getImageData(left, top, across, down)
    if (read) putImageData(read, toLeft, toTop)
  }
  return { getImageData, putImageData, drawImage }
}
