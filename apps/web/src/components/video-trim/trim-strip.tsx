import { Slider } from '@base-ui/react/slider'
import { cn } from 'cn'
import { ChevronLeftIcon, ChevronRightIcon } from 'lucide-react'

import type { VideoTrim } from '@/lib/api/schema.gen'
import { formatTenths } from '@/lib/format'
import { endingAt, startingAt } from '@/lib/trim'
import { m } from '@/paraglide/messages'

import { FilmStrip } from './film-strip'

/** What an arrow key and the same with Shift move a handle by, in milliseconds. */
const STEP_MS = 100
const LARGE_STEP_MS = 1000

export type Edge = 'start' | 'end'

const HANDLES = [
  {
    edge: 'start',
    label: m.trim_start,
    icon: ChevronLeftIcon,
    side: 'right-0 before:right-0 rounded-l-lg',
    input: '[&>input]:right-0',
  },
  {
    edge: 'end',
    label: m.trim_end,
    icon: ChevronRightIcon,
    side: 'left-0 before:left-0 rounded-r-lg',
    input: '[&>input]:left-0',
  },
] as const

const percent = (value: number, of: number) => `${(value / of) * 100}%`

/**
 * The whole video from left to right, with a handle at each end of the part to keep and the place it is at, which goes
 * where one presses.
 */
export function TrimStrip({
  src,
  durationMs,
  part,
  placeMs,
  onChange,
  onSettle,
  onPlace,
}: {
  /** What to draw the pictures from, once that plays. */
  src: string | undefined
  durationMs: number
  part: VideoTrim
  placeMs: number
  onChange: (part: VideoTrim, edge: Edge) => void
  /** The end of a drag or of a key press. */
  onSettle: () => void
  onPlace: (placeMs: number) => void
}) {
  const kept = [part.startMs, part.endMs]
  return (
    // The handles stand outside of what they keep.
    <div className="relative h-14 px-5 select-none">
      <Slider.Root
        aria-label={m.trim_place()}
        value={Math.min(placeMs, durationMs)}
        max={durationMs}
        step={STEP_MS}
        largeStep={LARGE_STEP_MS}
        onValueChange={(next) => onPlace(next)}
        className="size-full"
      >
        <Slider.Control className="size-full cursor-pointer touch-none">
          <Slider.Track className="relative size-full rounded-sm bg-muted">
            <div className="size-full overflow-hidden rounded-sm">
              <FilmStrip src={src} />
            </div>
            <div
              className="absolute inset-y-0 left-0 bg-background/70"
              style={{ width: percent(part.startMs, durationMs) }}
            />
            <div
              className="absolute inset-y-0 right-0 bg-background/70"
              style={{ left: percent(part.endMs, durationMs) }}
            />
            <Slider.Thumb
              getAriaLabel={() => m.trim_place()}
              getAriaValueText={(_, value) => formatTenths(value)}
              className="z-10 h-16 w-1 rounded-full bg-scrim-foreground shadow-md ring-1 ring-scrim has-focus-visible:ring-3 has-focus-visible:ring-ring"
            />
          </Slider.Track>
        </Slider.Control>
      </Slider.Root>
      <div className="pointer-events-none absolute inset-y-0 inset-x-5">
        <Slider.Root
          value={kept}
          max={durationMs}
          step={STEP_MS}
          largeStep={LARGE_STEP_MS}
          thumbCollisionBehavior="none"
          onValueChange={(next, { activeThumbIndex }) => {
            // The last step may be shorter than the others.
            const value = next[activeThumbIndex] > durationMs - STEP_MS ? durationMs : next[activeThumbIndex]
            if (activeThumbIndex === 0) onChange(startingAt(part, value, durationMs), 'start')
            else onChange(endingAt(part, value, durationMs), 'end')
          }}
          onValueCommitted={onSettle}
          className="size-full"
        >
          <Slider.Control className="size-full touch-none">
            <Slider.Track className="relative size-full">
              <Slider.Indicator className="h-full border-y-3 border-primary" />
              {HANDLES.map(({ edge, label, icon: Icon, side, input }, index) => (
                <Slider.Thumb
                  key={edge}
                  index={index}
                  getAriaLabel={() => label()}
                  getAriaValueText={(_, value) => formatTenths(value)}
                  // Without a width it is where its value is; what a screen reader finds has one.
                  className={cn(
                    'group pointer-events-auto h-full w-0 cursor-ew-resize touch-none [&>input]:w-10!',
                    input,
                  )}
                >
                  <span
                    className={cn(
                      'absolute inset-y-0 flex w-5 items-center before:absolute before:inset-y-0 before:w-10 justify-center bg-primary text-primary-foreground group-has-focus-visible:ring-3 group-has-focus-visible:ring-ring',
                      side,
                    )}
                  >
                    <Icon aria-hidden className="size-4" />
                  </span>
                </Slider.Thumb>
              ))}
            </Slider.Track>
          </Slider.Control>
        </Slider.Root>
      </div>
    </div>
  )
}
