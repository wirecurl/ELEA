import { vi } from 'vitest'

/** Lays every element out as a window of `width` × `height` at the origin; happy-dom has no layout. */
export function withWindowLayout(width = 1000, height = 800) {
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(width)
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(height)
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue(DOMRect.fromRect({ width, height }))
}
