import { Slider } from '@base-ui/react/slider'
import { cn } from 'cn'
import { type PointerEvent, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react'

import type { TimelineBucket } from '@/lib/api/schema.gen'
import { formatMonth } from '@/lib/format'
import { yearMarks } from '@/lib/timeline/scrubber'
import { scrollMoves, subscribeScroll } from '@/lib/window-scroll'
import { m } from '@/paraglide/messages'

/** The least room between two year labels, in pixels. */
const MARK_GAP = 18
/** The tick's centre stays this far from either end of the scrubber. */
const INSET = 12
/** Page Up and Page Down move this many months. */
const LARGE_STEP = 12
const STEPS: Partial<Record<string, number>> = {
  ArrowUp: -1,
  ArrowRight: -1,
  ArrowDown: 1,
  ArrowLeft: 1,
  PageUp: -LARGE_STEP,
  PageDown: LARGE_STEP,
}

const maxScroll = () => Math.max(0, document.documentElement.scrollHeight - window.innerHeight)

/** The pill beside the tick or the pointer that names a month. */
const pill =
  'pointer-events-none absolute flex h-6.5 items-center rounded-full px-2.5 text-xs font-semibold whitespace-nowrap'

/**
 * The desktop app's scrubber: the years down the side of the page, each as far down as its photos are, and a tick
 * where the page is. It shows while the page moves or the pointer is on it. Dragging moves the page with the
 * pointer; resting on it names the month a click would go to. As a slider for the keyboard, it steps by months.
 */
export function TimelineScrubber({
  buckets,
  current,
  onJump,
  scrollOf,
  monthAt,
}: {
  /** Newest first. */
  buckets: readonly TimelineBucket[]
  /** The index of the month in view. */
  current: number
  onJump: (bucket: number) => void
  /** Where the page scrolls to show a month at its top. */
  scrollOf: (bucket: number) => number
  /** The index of the month at the top of the page when it is scrolled to `scroll`. */
  monthAt: (scroll: number) => number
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
  const track = Math.max(1, height - 2 * INSET)
  const marks = useMemo(
    () => yearMarks(buckets, (bucket) => scrollOf(bucket) / (maxScroll() || 1), track, MARK_GAP),
    [buckets, scrollOf, track],
  )
  // Pixels down the track, so the scrubber renders again only when its tick moves.
  const position = useSyncExternalStore(subscribeScroll, () => {
    const range = maxScroll()
    return range > 0 ? Math.round((window.scrollY / range) * track) : 0
  })
  const moving = useSyncExternalStore(subscribeScroll, scrollMoves)
  const [hovered, setHovered] = useState(false)
  const [aim, setAim] = useState<number>()

  // Holds the month asked for until the timeline has moved, so keys pressed faster than it scrolls still add up.
  const [asked, setAsked] = useState<{ bucket: number; from: number }>()
  const bucket = asked?.from === current ? asked.bucket : current
  const last = buckets.length - 1
  const go = (to: number) => {
    const target = Math.min(Math.max(to, 0), last)
    if (target === bucket) return
    setAsked({ bucket: target, from: current })
    onJump(target)
  }
  const shown = buckets[bucket]?.month
  const aimed = aim === undefined ? undefined : buckets[monthAt((aim / track) * maxScroll())]?.month

  const onPointerMove = (event: PointerEvent) => {
    const rect = control.current?.getBoundingClientRect()
    if (!rect || event.buttons !== 0) return
    setAim(Math.min(Math.max(event.clientY - rect.top - INSET, 0), track))
  }

  return (
    <Slider.Root
      orientation="vertical"
      min={0}
      max={track}
      step={1}
      thumbAlignment="edge"
      // Counted up from the bottom in pixels of the track, where the page runs down from the top.
      value={track - position}
      onValueChange={(value) => window.scrollTo({ top: ((track - value) / track) * maxScroll() })}
      data-shown={hovered || moving || undefined}
      className="group/scrubber size-full opacity-0 transition-opacity duration-300 ease-out has-[:focus-visible]:opacity-100 data-[dragging]:opacity-100 data-[shown]:opacity-100 motion-reduce:transition-none"
    >
      <Slider.Control
        ref={control}
        onPointerEnter={() => setHovered(true)}
        onPointerLeave={() => {
          setHovered(false)
          setAim(undefined)
        }}
        onPointerDown={() => setAim(undefined)}
        onPointerMove={onPointerMove}
        className="relative flex size-full cursor-pointer touch-none justify-end select-none"
      >
        {marks.map((mark) => (
          <span
            key={mark.year}
            aria-hidden
            className="pointer-events-none absolute right-6 -translate-y-1/2 rounded-full bg-frosted px-1.5 py-px text-xs font-medium text-foreground tabular-nums backdrop-blur-xl backdrop-saturate-150"
            style={{ top: INSET + mark.offset }}
          >
            {mark.year}
          </span>
        ))}
        {aim !== undefined && aimed && (
          <span
            aria-hidden
            className="pointer-events-none absolute right-3 -translate-y-1/2"
            style={{ top: INSET + aim }}
          >
            <span className="block h-0.5 w-2.75 rounded-full bg-foreground" />
            <span
              className={cn(pill, 'top-1/2 right-full mr-2 -translate-y-1/2 border bg-popover text-popover-foreground')}
            >
              {formatMonth(aimed)}
            </span>
          </span>
        )}
        <Slider.Track className="relative mr-4 h-full w-0.75">
          <Slider.Thumb
            aria-label={m.timeline_scrubber()}
            onKeyDownCapture={(event) => {
              // Months rather than pixels; Home goes to the top and End to the bottom, as on the page itself.
              const step = STEPS[event.key]
              if (step === undefined && event.key !== 'Home' && event.key !== 'End') return
              event.preventDefault()
              go(step === undefined ? (event.key === 'Home' ? 0 : last) : bucket + step)
            }}
            getAriaValueText={() => (shown ? formatMonth(shown) : '')}
            className="flex h-6 w-0.75 items-center rounded-full outline-none has-[:focus-visible]:ring-3 has-[:focus-visible]:ring-ring"
          >
            <span className="h-5.5 w-full rounded-full bg-foreground" />
            {shown && (
              <span
                className={cn(
                  pill,
                  'top-1/2 right-full mr-2 -translate-y-1/2 bg-foreground text-background opacity-0 transition-opacity duration-200 group-has-[:focus-visible]/scrubber:opacity-100 group-data-[dragging]/scrubber:opacity-100 motion-reduce:transition-none',
                  (moving || hovered) && aim === undefined && 'opacity-100',
                )}
              >
                {formatMonth(shown)}
              </span>
            )}
          </Slider.Thumb>
        </Slider.Track>
      </Slider.Control>
    </Slider.Root>
  )
}
