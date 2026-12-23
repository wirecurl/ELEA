import { type RefObject, useLayoutEffect, useState } from 'react'

/** The element's size, measured before it is first painted; the element is there once `present`. */
export function useSize(element: RefObject<HTMLElement | null>, present = true) {
  const [size, setSize] = useState<{ width: number; height: number }>()
  useLayoutEffect(() => {
    const target = element.current
    if (!target) return
    const { width, height } = target.getBoundingClientRect()
    // What lies in the element is laid out before it is painted, which only a layout effect can measure.
    // oxlint-disable-next-line react/set-state-in-effect
    setSize({ width, height })
    const observer = new ResizeObserver(([entry]) => {
      if (entry) setSize({ width: entry.contentRect.width, height: entry.contentRect.height })
    })
    observer.observe(target)
    return () => observer.disconnect()
  }, [element, present])
  return size
}
