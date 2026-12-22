import { vi } from 'vitest'

/** Lays every element out as a window of `width` × `height` at the origin; happy-dom has no layout. */
export function withWindowLayout(width = 1000, height = 800) {
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(width)
  vi.spyOn(HTMLElement.prototype, 'clientHeight', 'get').mockReturnValue(height)
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue(DOMRect.fromRect({ width, height }))
}

/** Stands in for `ResizeObserver`, which never fires in happy-dom; the returned call tells every observer. */
export function withResizeObserver(): () => void {
  const observers = new Set<{ observer: ResizeObserver; callback: ResizeObserverCallback; targets: Set<Element> }>()
  class Observer implements ResizeObserver {
    private readonly targets = new Set<Element>()
    constructor(callback: ResizeObserverCallback) {
      observers.add({ observer: this, callback, targets: this.targets })
    }
    observe(target: Element) {
      this.targets.add(target)
    }
    unobserve(target: Element) {
      this.targets.delete(target)
    }
    disconnect() {
      this.targets.clear()
    }
  }
  vi.stubGlobal('ResizeObserver', Observer)
  return () => {
    for (const { observer, callback, targets } of observers) {
      if (targets.size === 0) continue
      const entries = [...targets].map((target) => ({
        target,
        contentRect: target.getBoundingClientRect(),
        borderBoxSize: [],
        contentBoxSize: [],
        devicePixelContentBoxSize: [],
      }))
      callback(entries, observer)
    }
  }
}
