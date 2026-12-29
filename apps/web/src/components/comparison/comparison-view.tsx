import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { ChevronLeftIcon, ChevronRightIcon, KeyboardIcon, XIcon } from 'lucide-react'
import { type KeyboardEvent, type Ref, useEffect, useRef, useState } from 'react'
import { toast } from 'sonner'

import { ASSET_KEYS, STARS } from '@/components/selection/asset-keys'
import { ShortcutsDialog } from '@/components/shortcuts'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { SLIDE_GAP } from '@/components/viewer/motion'
import { StagePictures } from '@/components/viewer/stage'
import { ToolbarButton } from '@/components/viewer/toolbar-button'
import { useSlide } from '@/components/viewer/use-slide'
import { useSwipe } from '@/components/viewer/use-swipe'
import { ZoomControls } from '@/components/zoom/zoom-controls'
import { useMediaQuery } from '@/hooks/use-media-query'
import { useSize } from '@/hooks/use-size'
import type { ShortcutSection } from '@/hooks/use-shortcuts'
import {
  arrange,
  type Arrangement,
  atFullSize,
  bringBack,
  compare,
  comparedOf,
  firstOnScreen,
  focusIndex,
  focusOn,
  indexAfter,
  MOST_COMPARED,
  takeOut,
  turnTo,
} from '@/lib/comparison'
import { isMenuKey, openContextMenu } from '@/lib/context-menu'
import { runShortcut } from '@/lib/entries'
import { formatCount } from '@/lib/format'
import { asksForShortcuts, HELP_KEY, isShortcut } from '@/lib/shortcuts'
import { actualScale, clamp, closeUpOf, FIT, type Frame, TOGGLE_KEY, type View, zoomBy, zoomOfKey } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

import type { Compared as ComparedPhotos } from './comparison-context'
import { ComparisonPane } from './comparison-pane'
import { FinishDialog } from './finish-dialog'
import { type ComparedPhoto, useComparedPhotos } from './use-compared-photos'
import { COMPARISON_KEYS, usePhotoEntries } from './use-photo-entries'

/** Between the panes, in pixels. */
const GAP = 4
/** Where there is no room for more, two photos are on screen and a swipe leads to the next. */
const IN_PAIRS = '(max-width: 767px), (max-height: 479px)'

type ComparedProps = Omit<ComparedPhotos, 'urls'> & { onClose: () => void }

/**
 * Photos beside each other on the whole screen, zoomed and panned together at the same spot. Taking one out only makes
 * room for the others; what becomes of those taken out is asked at the end.
 */
export function ComparisonView({ onClose, ...compared }: ComparedProps) {
  const content = useRef<HTMLDivElement>(null)
  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          initialFocus={content}
          className="fixed inset-0 z-50 bg-background text-foreground outline-none motion-safe:animate-in motion-safe:fade-in-0"
        >
          <Compared ref={content} onClose={onClose} {...compared} />
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}

const PANES = 'absolute inset-0 flex flex-wrap content-center justify-center gap-1'

function Compared({ ref, entries, from, onTrashed, onClose }: ComparedProps & { ref: Ref<HTMLDivElement> }) {
  const stage = useRef<HTMLDivElement>(null)
  const track = useRef<HTMLDivElement>(null)
  const focusedPane = useRef<HTMLElement>(null)
  const area = useSize(stage)
  const room = useMediaQuery(IN_PAIRS) ? 2 : MOST_COMPARED
  const { photos, gone, failed, pending } = useComparedPhotos(entries)
  const [comparison, setComparison] = useState(() =>
    compare(
      entries.map(({ id }) => id),
      from,
    ),
  )
  const [view, setView] = useState<View>(FIT)
  const [finishing, setFinishing] = useState(false)
  const [help, setHelp] = useState(false)

  const numberOf = (id: string) => comparison.ids.indexOf(id) + 1
  const shown = comparedOf(comparison, gone)
  const index = focusIndex(comparison, shown)
  const focused = shown[index]
  const first = firstOnScreen(comparison, shown.length, room)
  const screenAt = (start: number) => {
    const from = firstOnScreen({ first: Math.max(0, start) }, shown.length, room)
    return shown.slice(from, from + room)
  }
  const photosAt = (start: number) => screenAt(start).flatMap((id) => photos.get(id) ?? [])
  const onScreen = screenAt(first)
  const arranged = (ids: readonly string[]) =>
    area &&
    arrange(
      { width: area.width, height: area.height },
      ids.map((id) => aspectOf(photos.get(id))),
      GAP,
    )
  const panes = arranged(onScreen)
  const full = atFullSize(
    onScreen.flatMap((id) => {
      const photo = photos.get(id)
      return photo ? [{ id, pixels: photo.picture.pixels }] : []
    }),
    focused === undefined ? comparison.recent : [focused, ...comparison.recent],
  )

  const out = comparison.out.filter((id) => !gone.has(id))
  const deletable = out.flatMap((id) => photos.get(id)?.asset ?? [])
  const takingOut = (id: string) => ({
    blocked: shown.length === 1 ? m.compare_last() : undefined,
    run: () => setComparison((current) => takeOut(current, comparedOf(current, gone), id)),
  })
  const backAgain = (id: string | undefined) => setComparison((current) => bringBack(current, gone, id, room))
  const focus = (id: string) =>
    setComparison((current) =>
      current.focus.id === id ? current : focusOn(current, comparedOf(current, gone), id, room),
    )
  const finish = () => (deletable.length > 0 ? setFinishing(true) : onClose())

  const lost = comparison.ids.filter((id) => gone.has(id) && !comparison.out.includes(id)).length
  const told = useRef(0)
  const nothingLeft = !pending && shown.length === 0
  useEffect(() => {
    const more = lost - told.current
    told.current = lost
    if (more > 0) toast.info(m.compare_gone({ count: more, shown: formatCount(more) }))
    if (nothingLeft) onClose()
  }, [lost, nothingLeft, onClose])

  // The focus follows the photo the keys act on, also when that has just left, but stays at the controls.
  const ready = !pending && panes !== undefined
  useEffect(() => {
    const active = document.activeElement
    if (!ready || !focusedPane.current) return
    if (active === document.body || active?.contains(stage.current) || stage.current?.contains(active))
      focusedPane.current.focus({ preventScroll: true })
  }, [ready, focused])

  const photo = focused === undefined ? undefined : photos.get(focused)
  const frame: Frame | undefined = photo && panes && { ...panes, aspect: aspectOf(photo) }
  const actual = frame && photo ? actualScale(frame, photo.picture.pixels.width, window.devicePixelRatio || 1) : 1
  const zoom = (next: (view: View, frame: Frame) => View) => {
    if (frame) setView((current) => next(clamp(current, frame), frame))
  }

  const slide = useSlide({ stage, track }, onScreen.join())
  const [earlier, later] = [first > 0, first + room < shown.length]
  const turn = (towards: 'previous' | 'next') => {
    slide(towards)
    setComparison((current) => turnTo(current, comparedOf(current, gone), towards === 'next' ? 1 : -1, room))
  }
  const nothing = useRef<HTMLElement>(null)
  const swipe = useSwipe(
    { stage, track, frame: nothing, ground: nothing, controls: nothing },
    {
      swipes: view.scale <= 1 && (earlier || later),
      previous: earlier,
      next: later,
      onStep: turn,
      onDismiss: () => undefined,
      onTap: () => undefined,
    },
  )

  const { keys } = usePhotoEntries(photo, takingOut(focused ?? ''))
  const onKey = (event: KeyboardEvent): boolean => {
    if (isMenuKey(event)) {
      if (focusedPane.current) openContextMenu(focusedPane.current)
      return true
    }
    if (event.altKey || event.ctrlKey || event.metaKey) return false
    const target = indexAfter(event.key, index, shown.length, room === 2 ? 1 : (panes?.columns ?? 1))
    if (target !== undefined) {
      const id = shown[target]
      if (id !== undefined) focus(id)
    } else if (asksForShortcuts(event)) setHelp(true)
    else if (isShortcut(event, COMPARISON_KEYS.bringBack)) backAgain(out.at(-1))
    else if (!runShortcut(keys, event)) {
      const next = zoomOfKey(event, closeUpOf(actual))
      if (!next) return false
      zoom(next)
    }
    return true
  }

  return (
    <div
      ref={ref}
      tabIndex={-1}
      onFocus={({ target, currentTarget }) => {
        // The dialog gives it the focus once it is open, which may be after the photos are there.
        if (target === currentTarget) focusedPane.current?.focus({ preventScroll: true })
      }}
      onKeyDown={(event) => {
        // Keys in a menu or dialog over it reach it through React's portals; they are not its own.
        if (event.defaultPrevented || !(event.target instanceof Node) || !event.currentTarget.contains(event.target))
          return
        if (onKey(event)) event.preventDefault()
      }}
      className="flex size-full flex-col overflow-hidden outline-none"
    >
      <header className="flex shrink-0 items-center gap-1 px-2 py-2 sm:gap-2 sm:px-3">
        <ToolbarButton label={m.ui_close()} shortcut="Escape" onClick={onClose}>
          <XIcon />
        </ToolbarButton>
        <DialogPrimitive.Title aria-live="polite" className="min-w-0 flex-1 truncate px-1 font-medium">
          {m.compare_title({ count: shown.length, shown: formatCount(shown.length) })}
        </DialogPrimitive.Title>
        <ZoomControls
          scale={view.scale}
          actual={actual}
          onZoom={(factor) => zoom((current, pane) => zoomBy(current, pane, factor))}
          onReset={() => setView(FIT)}
        />
        <div className="max-sm:hidden">
          <ToolbarButton label={m.shortcuts_title()} shortcut={HELP_KEY} onClick={() => setHelp(true)}>
            <KeyboardIcon />
          </ToolbarButton>
        </div>
        <Button disabled={!ready} onClick={finish}>
          {m.compare_keep()}
        </Button>
      </header>

      <div
        ref={stage}
        onPointerDown={swipe.onPointerDown}
        onPointerMove={swipe.onPointerMove}
        onPointerUp={swipe.onPointerUp}
        onPointerCancel={swipe.onPointerCancel}
        className="relative mx-1 min-h-0 flex-1 overflow-hidden"
      >
        {!ready ? (
          <div className="flex size-full items-center justify-center">
            <Spinner className="size-6 text-muted-foreground" />
          </div>
        ) : (
          <div ref={track} className="absolute inset-0">
            {earlier && (
              <Beside side={-1} photos={photosAt(first - room)} arrangement={arranged(screenAt(first - room))} />
            )}
            <div className={PANES}>
              {onScreen.map((id) => (
                <ComparisonPane
                  key={id}
                  ref={id === focused ? focusedPane : null}
                  number={numberOf(id)}
                  photo={photos.get(id)}
                  failure={failed.get(id)}
                  size={{ width: panes.width, height: panes.height }}
                  focused={id === focused}
                  view={view}
                  setView={setView}
                  withheld={photos.get(id)?.asset ? (full.has(id) ? undefined : 'memory') : 'album'}
                  takeOut={takingOut(id)}
                  onFocus={() => focus(id)}
                />
              ))}
            </div>
            {later && (
              <Beside side={1} photos={photosAt(first + room)} arrangement={arranged(screenAt(first + room))} />
            )}
          </div>
        )}
      </div>

      <footer className="flex shrink-0 items-center gap-2 px-2 py-2 empty:hidden sm:px-3">
        {out.length > 0 && (
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <p className="shrink-0 text-sm text-muted-foreground max-sm:sr-only">
              {m.compare_out({ count: out.length, shown: formatCount(out.length) })}
            </p>
            <ul className="flex min-w-0 gap-1.5 overflow-x-auto p-1">
              {out.map((id) => (
                <li key={id} className="shrink-0">
                  <TakenOut number={numberOf(id)} photo={photos.get(id)} onClick={() => backAgain(id)} />
                </li>
              ))}
            </ul>
          </div>
        )}
        {(earlier || later) && (
          <div className="ml-auto flex shrink-0 items-center">
            <ToolbarButton label={m.compare_previous()} disabled={!earlier} onClick={() => turn('previous')}>
              <ChevronLeftIcon />
            </ToolbarButton>
            <span className="text-sm text-muted-foreground tabular-nums">
              {m.compare_position({
                from: formatCount(first + 1),
                to: formatCount(first + onScreen.length),
                total: formatCount(shown.length),
              })}
            </span>
            <ToolbarButton label={m.compare_next()} disabled={!later} onClick={() => turn('next')}>
              <ChevronRightIcon />
            </ToolbarButton>
          </div>
        )}
      </footer>

      <FinishDialog
        open={finishing}
        onOpenChange={setFinishing}
        photos={deletable}
        foreign={out.length - deletable.length}
        onTrashed={onTrashed}
        onDone={onClose}
      />
      <ShortcutsDialog
        open={help}
        onOpenChange={setHelp}
        sections={[comparisonShortcuts()]}
        note={m.compare_shortcuts_mouse()}
      />
    </div>
  )
}

const aspectOf = (photo: ComparedPhoto | undefined) => {
  const { width, height } = photo?.picture.pixels ?? { width: 0, height: 0 }
  return width > 0 && height > 0 ? width / height : 1.5
}

/** The photos a swipe leads to, beside those on screen. */
function Beside({
  side,
  photos,
  arrangement,
}: {
  side: 1 | -1
  photos: readonly ComparedPhoto[]
  arrangement: Arrangement | undefined
}) {
  return (
    <div aria-hidden className={PANES} style={{ transform: `translateX(calc(${side} * (100% + ${SLIDE_GAP}px)))` }}>
      {photos.map(({ id, picture }) => (
        <div key={id} style={{ width: arrangement?.width, height: arrangement?.height }}>
          <StagePictures thumbnail={picture.thumbnail} preview={picture.preview} />
        </div>
      ))}
    </div>
  )
}

/** A photo taken out, which a click brings back. */
function TakenOut({
  number,
  photo,
  onClick,
}: {
  number: number
  photo: ComparedPhoto | undefined
  onClick: () => void
}) {
  const label = m.compare_bring_back({ number })
  return (
    <Tooltip>
      <TooltipTrigger
        render={
          <button
            type="button"
            aria-label={label}
            onClick={onClick}
            className="relative block size-10 overflow-hidden rounded-lg bg-muted opacity-70 transition-opacity outline-none hover:opacity-100 focus-visible:opacity-100 focus-visible:ring-3 focus-visible:ring-ring/30"
          />
        }
      >
        {photo && <img src={photo.picture.thumbnail} alt="" draggable={false} className="size-full object-cover" />}
        <span className="absolute right-0.5 bottom-0.5 rounded-sm bg-scrim px-1 text-[0.625rem] leading-4 font-semibold text-scrim-foreground">
          {number}
        </span>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  )
}

/** The shortcuts of the comparison, for their overview. */
const comparisonShortcuts = (): ShortcutSection => ({
  title: m.compare(),
  items: [
    { keys: ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'], label: m.shortcuts_move() },
    { keys: [COMPARISON_KEYS.takeOut], label: m.compare_take_out() },
    { keys: [COMPARISON_KEYS.bringBack], label: m.compare_bring_back_last() },
    { keys: [ASSET_KEYS.favourite], label: m.shortcuts_favourite() },
    { keys: STARS, label: m.shortcuts_stars() },
    { keys: ['+', '-', TOGGLE_KEY], label: m.zoom_keys_close() },
    { keys: ['Shift+F10'], label: m.shortcuts_menu() },
    { keys: ['Escape'], label: m.ui_close() },
  ],
})
