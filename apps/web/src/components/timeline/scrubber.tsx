import { Slider } from '@base-ui/react/slider'
import { useLayoutEffect, useMemo, useRef, useState } from 'react'

import type { TimelineBucket } from '@/lib/api/schema.gen'
import { formatMonth } from '@/lib/format'
import { yearMarks } from '@/lib/timeline/scrubber'
import { m } from '@/paraglide/messages'

/** The least room between two year labels, in pixels. */
const MARK_GAP = 20
/** Page Up and Page Down move this many months. */
const LARGE_STEP = 12

/**
 * A vertical slider along the timeline with a step per month, newest at the top and the years beside it. It follows
 * the month in view; dragging it or its arrow keys jump to another.
 */
export function TimelineScrubber({
  buckets,
  current,
  onJump,
}: {
  /** Newest first. */
  buckets: readonly TimelineBucket[]
  /** The index of the month in view. */
  current: number
  onJump: (bucket: number) => void
}) {
  const control = useRef<HTMLDivElement>(null)
  const [height, setHeight] = useState(0)
  useLayoutEffect(() => {
    const element = control.current
    if (!element) return
    const update = () => setHeight(element.clientHeight)
    update()
    const observer = new ResizeObserver(update)
    observer.observe(element)
    return () => observer.disconnect()
  }, [])
  const marks = useMemo(() => yearMarks(buckets, height, MARK_GAP), [buckets, height])
  // Holds the month asked for until the timeline has moved, so keys pressed faster than it scrolls still add up.
  const [asked, setAsked] = useState<{ bucket: number; from: number }>()
  const bucket = asked?.from === current ? asked.bucket : current
  const last = buckets.length - 1
  // The slider counts up from the bottom; the timeline runs from the newest month at the top.
  const monthAt = (value: number) => buckets[last - value]?.month
  const shown = buckets[bucket]?.month
  const go = (to: number) => {
    setAsked({ bucket: to, from: current })
    onJump(to)
  }

  return (
    <Slider.Root
      orientation="vertical"
      min={0}
      max={last}
      step={1}
      largeStep={LARGE_STEP}
      thumbAlignment="edge"
      value={last - bucket}
      onValueChange={(value) => go(last - value)}
      className="group/scrubber size-full"
    >
      <Slider.Control
        ref={control}
        className="relative flex size-full cursor-pointer touch-none justify-end select-none"
      >
        {marks.map((mark) => (
          <span
            key={mark.year}
            aria-hidden
            className="pointer-events-none absolute right-3 hidden -translate-y-1/2 text-[0.625rem] leading-none font-medium text-muted-foreground tabular-nums md:block lg:text-xs"
            style={{ top: mark.offset }}
          >
            {mark.year}
          </span>
        ))}
        <Slider.Track className="relative mr-1 h-full w-0.5 rounded-full bg-border">
          <Slider.Thumb
            aria-label={m.timeline_scrubber()}
            onKeyDownCapture={(event) => {
              // Like the page itself, Home goes to the top and End to the bottom, where the slider has them reversed.
              if (event.key !== 'Home' && event.key !== 'End') return
              event.preventDefault()
              go(event.key === 'Home' ? 0 : last)
            }}
            getAriaValueText={(_, value) => {
              const month = monthAt(value)
              return month ? formatMonth(month) : ''
            }}
            className="h-6 w-1.5 rounded-full bg-primary shadow outline-none has-[:focus-visible]:ring-3 has-[:focus-visible]:ring-ring"
          >
            {shown && (
              <span className="pointer-events-none absolute top-1/2 right-full mr-2 -translate-y-1/2 rounded-full bg-popover px-2.5 py-1 text-xs font-medium whitespace-nowrap text-popover-foreground opacity-0 shadow-md transition-opacity group-has-[:focus-visible]/scrubber:opacity-100 group-data-[dragging]/scrubber:opacity-100 motion-reduce:transition-none">
                {formatMonth(shown)}
              </span>
            )}
          </Slider.Thumb>
        </Slider.Track>
      </Slider.Control>
    </Slider.Root>
  )
}
