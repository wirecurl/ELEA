import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { cn } from 'cn'
import {
  ChevronLeftIcon,
  ChevronRightIcon,
  PauseIcon,
  PlayIcon,
  TimerIcon,
  Volume2Icon,
  VolumeXIcon,
  XIcon,
} from 'lucide-react'
import {
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select'
import { Spinner } from '@/components/ui/spinner'
import { IDLE_MS } from '@/components/viewer/controls'
import { isTap, lockAxis, type Sample, swipeOutcome, velocity } from '@/components/viewer/gestures'
import { GLASS, ToolbarButton } from '@/components/viewer/toolbar-button'
import { formatWallClock } from '@/lib/format'
import { isShortcut } from '@/lib/shortcuts'
import { indexAt, loadSeconds, type Position, saveSeconds, SECONDS, type Slide } from '@/lib/slideshow'
import { m } from '@/paraglide/messages'

import { type Role, SlideLayer } from './slide-layer'
import type { Slides } from './slides'
import { useWakeLock } from './use-wake-lock'

/** So many slides before the last loaded one, more are asked for. */
const AHEAD = 4
/** After so many in a row that cannot be shown, something else is wrong, such as the connection. */
const MAX_FAILURES = 3
const MUTE_KEY = 'M'

const subscribeVisibility = (onChange: () => void) => {
  document.addEventListener('visibilitychange', onChange)
  return () => document.removeEventListener('visibilitychange', onChange)
}

/** Whether the user is at a control, or has the choice of the time open. */
const HELD = [
  '[data-control]:has(:focus-visible)',
  '[data-control]:has([aria-expanded="true"])',
  // A finger leaves its last button hovered.
  ...(window.matchMedia('(hover: hover)').matches ? ['[data-control]:hover'] : []),
].join()

/** The controls show on activity and hide a moment later. */
function useControls(stage: RefObject<HTMLElement | null>) {
  const [shown, setShown] = useState(true)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  const wake = useCallback(
    function wake() {
      setShown(true)
      clearTimeout(timer.current)
      timer.current = setTimeout(() => {
        if (stage.current?.querySelector(HELD)) wake()
        else setShown(false)
      }, IDLE_MS)
    },
    [stage],
  )
  useEffect(() => {
    timer.current = setTimeout(wake)
    return () => clearTimeout(timer.current)
  }, [wake])
  const hide = () => {
    clearTimeout(timer.current)
    setShown(false)
  }
  return { shown, wake, toggle: () => (shown ? hide() : wake()) }
}

/**
 * Shows `slides` one after the other on the whole screen, from `from` on, and starts over there after the last. One
 * comes in once it is decoded; those that cannot be shown are left out.
 */
export function Player({
  slides,
  earlier,
  later,
  failed,
  loading,
  from,
  stage,
  onShow,
  onClose,
}: Slides & {
  from: string | undefined
  /** Has the focus, and with it the keys. */
  stage: RefObject<HTMLDivElement | null>
  /** The asset on screen now. */
  onShow: (id: string) => void
  onClose: () => void
}) {
  const [wanted, setWanted] = useState<Position>({ id: from, index: 0 })
  const [towards, setTowards] = useState<1 | -1>(1)
  /** Asked to go on while the next one was not loaded yet. */
  const [due, setDue] = useState(false)
  const [shown, setShown] = useState<{ slide: Slide; under?: Slide }>()
  const [pictures, setPictures] = useState<ReadonlyMap<string, 'ready' | 'failed'>>(new Map())
  const [failures, setFailures] = useState(0)
  const [paused, setPaused] = useState(false)
  const [muted, setMuted] = useState(false)
  const [seconds, setSeconds] = useState(loadSeconds)
  const visible = useSyncExternalStore(subscribeVisibility, () => document.visibilityState === 'visible')
  const controls = useControls(stage)

  const at = indexAt(slides, wanted)
  const goal = slides[at]
  const stuck =
    failures >= MAX_FAILURES || (slides.length > 0 && slides.every(({ id }) => pictures.get(id) === 'failed'))
  const unfinished = later !== undefined || loading || failed !== undefined
  const playing = !paused && visible && !stuck

  const step = (by: 1 | -1) => {
    setTowards(by)
    setDue(false)
    const next = slides[at + by]
    if (next) setWanted({ id: next.id, index: at + by })
    else if (by === 1 && unfinished) setDue(true)
    else if (by === 1) {
      const start = Math.max(indexAt(slides, { id: from, index: 0 }), 0)
      setWanted({ id: slides[start]?.id, index: start })
    }
  }

  if (due && (slides[at + 1] || !unfinished)) step(1)
  const state = goal && pictures.get(goal.id)
  if (goal && state === 'ready' && shown?.slide.id !== goal.id) {
    setShown({ slide: goal, under: shown?.slide })
    setFailures(0)
  }
  // One that cannot be shown is passed over the way it was reached, and at the first the other way.
  if (state === 'failed' && !stuck && !due) {
    setFailures(failures + 1)
    step(at === 0 ? 1 : towards)
  }

  const nearEnd = at >= slides.length - AHEAD
  useEffect(() => {
    if (loading || failed) return
    if (nearEnd && later) later()
    else if (at <= 0 && earlier) earlier()
  }, [loading, failed, nearEnd, at, later, earlier])
  const shownId = shown?.slide.id
  useEffect(() => {
    if (shownId !== undefined) onShow(shownId)
  }, [shownId, onShow])
  useWakeLock(playing && slides.length > 0)

  const toggle = () => {
    setPaused(!paused)
    controls.wake()
  }
  const retry = () => {
    setPictures(new Map([...pictures].filter(([, picture]) => picture === 'ready')))
    setFailures(0)
    failed?.retry()
  }

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    const onControl = event.target instanceof Element && event.target.closest('[data-control], [role="listbox"]')
    controls.wake()
    // A focused button takes the space bar for itself, the choice of the time the arrows as well.
    if (event.key === ' ' && !onControl) toggle()
    else if (event.target instanceof Element && event.target.closest('[role="combobox"], [role="listbox"]')) return
    else if (event.key === 'ArrowRight') step(1)
    else if (event.key === 'ArrowLeft') step(-1)
    else if (isShortcut(event, MUTE_KEY)) setMuted(!muted)
    else return
    event.preventDefault()
  }

  const drag = useRef<Sample[]>([])
  const onPointerUp = (event: PointerEvent) => {
    const samples = [...drag.current, sampleOf(event)]
    drag.current = []
    const [first] = samples
    const last = samples.at(-1)
    if (!first || !last || samples.length < 2) return
    if (isTap(first, last)) {
      if (event.pointerType === 'touch') controls.toggle()
      else if (event.button === 0) toggle()
      return
    }
    if (event.pointerType !== 'touch') return
    const [dx, dy] = [last.x - first.x, last.y - first.y]
    const outcome = swipeOutcome({
      axis: lockAxis(dx, dy) ?? 'x',
      dx,
      dy,
      speed: velocity(samples),
      width: window.innerWidth,
      height: window.innerHeight,
      previous: true,
      next: true,
    })
    if (outcome === 'close') onClose()
    else if (outcome !== 'stay') step(outcome === 'next' ? 1 : -1)
  }

  const roles = new Map<string, { slide: Slide; role: Role }>()
  const layer = (slide: Slide | undefined, role: Role) => {
    if (slide && !roles.has(slide.id)) roles.set(slide.id, { slide, role })
  }
  layer(shown?.slide, 'shown')
  layer(shown?.under, 'under')
  if (!stuck) for (const ahead of [goal, slides[at + 1], slides[at + 2]]) layer(ahead, 'ahead')
  const next = slides[at + 1]?.id

  let instead: ReactNode
  if (stuck || (failed && (!goal || due))) {
    instead = (
      <div className="w-full max-w-md">
        {failed ? (
          <LoadError error={failed.error} onRetry={retry} />
        ) : (
          <PagePlaceholder
            icon={PlayIcon}
            title={m.slideshow_failed_title()}
            description={m.slideshow_failed_description()}
            action={
              <Button variant="outline" onClick={retry}>
                {m.error_retry()}
              </Button>
            }
          />
        )}
      </div>
    )
  } else if (!goal && !loading) {
    instead = <p className="text-muted-foreground">{m.slideshow_empty()}</p>
  } else if (shown?.slide.id !== goal?.id) {
    instead = <Spinner className="size-6 animate-in text-muted-foreground delay-1000 fill-mode-both fade-in" />
  }

  const caption = shown?.slide.capture && formatWallClock(shown.slide.capture.local)
  const items = SECONDS.map((value) => ({ value, label: m.slideshow_seconds({ shown: String(value) }) }))
  return (
    <div
      ref={stage}
      tabIndex={-1}
      onKeyDown={onKeyDown}
      onPointerMove={(event) => event.pointerType !== 'touch' && controls.wake()}
      data-controls={controls.shown ? 'shown' : 'hidden'}
      className="group/slideshow relative isolate size-full outline-none data-[controls=hidden]:cursor-none"
    >
      <div
        className="absolute inset-0 isolate touch-none select-none"
        onPointerDown={(event) => {
          drag.current = event.isPrimary ? [sampleOf(event)] : []
        }}
        onPointerMove={(event) => {
          if (drag.current.length > 0) drag.current = [...drag.current, sampleOf(event)]
        }}
        onPointerUp={onPointerUp}
        onPointerCancel={() => {
          drag.current = []
        }}
      >
        {[...roles.values()].map(({ slide, role }) => (
          <SlideLayer
            key={slide.id}
            slide={slide}
            role={role}
            prepares={slide.id === next || slide.id === goal?.id}
            playing={playing}
            seconds={seconds}
            muted={muted}
            onReady={(id) => setPictures((current) => new Map(current).set(id, 'ready'))}
            onFail={(id) => setPictures((current) => new Map(current).set(id, 'failed'))}
            onDone={() => {
              if (shown?.slide.id === goal?.id) step(1)
            }}
            onSilenced={() => setMuted(true)}
          />
        ))}
      </div>
      {instead && (
        <div className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center p-4 *:pointer-events-auto">
          {instead}
        </div>
      )}
      <div data-control className={cn(CONTROL, 'inset-x-3 top-3 flex min-w-0 items-center gap-2')}>
        <ToolbarButton label={m.ui_close()} shortcut="Escape" onClick={onClose} className={GLASS}>
          <XIcon />
        </ToolbarButton>
        {caption && (
          <p className={`${GLASS} flex h-10 min-w-0 items-center rounded-full px-4 text-sm`}>
            <span className="truncate">{caption}</span>
          </p>
        )}
      </div>
      <div
        data-control
        // Clicked with the mouse, a button leaves the space bar to the slideshow.
        onMouseDown={(event) => {
          if (event.target instanceof Element && !event.target.closest('[role="combobox"]')) event.preventDefault()
        }}
        className={cn(
          CONTROL,
          GLASS,
          'bottom-[max(--spacing(3),env(safe-area-inset-bottom))] left-1/2 flex -translate-x-1/2 items-center gap-0.5 rounded-full p-1',
        )}
      >
        <ToolbarButton
          label={m.viewer_previous()}
          shortcut="ArrowLeft"
          disabled={at <= 0 && !earlier}
          onClick={() => step(-1)}
          className="bg-transparent backdrop-blur-none"
        >
          <ChevronLeftIcon />
        </ToolbarButton>
        <ToolbarButton
          label={paused ? m.slideshow_play() : m.slideshow_pause()}
          shortcut="Space"
          onClick={toggle}
          className="bg-transparent backdrop-blur-none"
        >
          {paused ? <PlayIcon /> : <PauseIcon />}
        </ToolbarButton>
        <ToolbarButton
          label={m.viewer_next()}
          shortcut="ArrowRight"
          disabled={slides.length <= 1 && !later}
          onClick={() => step(1)}
          className="bg-transparent backdrop-blur-none"
        >
          <ChevronRightIcon />
        </ToolbarButton>
        {shown?.slide.kind === 'video' && (
          <ToolbarButton
            label={muted ? m.slideshow_unmute() : m.slideshow_mute()}
            shortcut={MUTE_KEY}
            onClick={() => setMuted(!muted)}
            className="bg-transparent backdrop-blur-none"
          >
            {muted ? <VolumeXIcon /> : <Volume2Icon />}
          </ToolbarButton>
        )}
        <Select
          items={items}
          value={seconds}
          onOpenChange={(open) => !open && stage.current?.focus()}
          onValueChange={(value) => {
            if (value === null) return
            setSeconds(value)
            saveSeconds(value)
          }}
        >
          <SelectTrigger aria-label={m.slideshow_time()} className="bg-transparent hover:bg-muted">
            <TimerIcon className="size-4" />
            <SelectValue />
          </SelectTrigger>
          <SelectContent className="dark" side="top" alignItemWithTrigger={false} finalFocus={false}>
            {items.map((item) => (
              <SelectItem key={item.value} value={item.value}>
                {item.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
      <DialogPrimitive.Title className="sr-only">{m.slideshow()}</DialogPrimitive.Title>
    </div>
  )
}

const CONTROL =
  'absolute z-20 transition-opacity duration-200 group-data-[controls=hidden]/slideshow:pointer-events-none group-data-[controls=hidden]/slideshow:opacity-0'

const sampleOf = (event: PointerEvent): Sample => ({ x: event.clientX, y: event.clientY, time: event.timeStamp })
