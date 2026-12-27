import { cn } from 'cn'
import { type CSSProperties, useLayoutEffect, useRef } from 'react'

/** Shows a canvas that was drawn elsewhere, as large as `style` says. */
export function CanvasHost({
  canvas,
  hidden,
  style,
}: {
  canvas: HTMLCanvasElement
  hidden: boolean
  style: CSSProperties
}) {
  const host = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    host.current?.replaceChildren(canvas)
  }, [canvas])
  return (
    <div
      ref={host}
      aria-hidden
      className={cn('pointer-events-none absolute origin-top-left *:block *:size-full', hidden && 'invisible')}
      style={style}
    />
  )
}
