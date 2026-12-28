import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { cn } from 'cn'
import { ChevronLeftIcon, ChevronRightIcon, XIcon } from 'lucide-react'
import {
  type ComponentProps,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { MENU_WIDTH, MenuEntries } from '@/components/menu-entries'
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from '@/components/ui/context-menu'
import { RevealContext } from '@/components/timeline/reveal'
import { useFocusReturn } from '@/hooks/use-focus-return'
import { useSize } from '@/hooks/use-size'
import type { TimelineAsset } from '@/lib/api/schema.gen'
import { isMenuKey, isTouch, openContextMenu, swallowLift } from '@/lib/context-menu'
import type { EntryGroups } from '@/lib/entries'
import { type Cut, viewBetween } from '@/lib/picture-cut'
import { type PhotoFile, useReadable } from '@/lib/readable'
import { FIT, needsOriginal, placement, zoomTransform } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

import { type ControlsEvent, HELD_CONTROL, hidesWhenIdle, IDLE_MS, initialControls, nextControls } from './controls'
import type { ShownPhoto } from './face-tags'
import { DOUBLE_TAP_MS, isDoubleTap, type Sample } from './gestures'
import { Ground } from './ground'
import { offsetOf, type Rect, SLIDE_GAP, slideStart, viewerMotion } from './motion'
import { GLASS, ToolbarButton } from './toolbar-button'
import type { FullSize } from './resource'
import { jumpAt } from './player'
import type { Player } from './use-player'
import { useSwipe } from './use-swipe'
import { useTileMotion } from './use-tile-motion'
import { useZoom } from './use-zoom'

/** A group of controls floating over the photo, which hides with the others. */
export const CONTROL =
  'pointer-events-auto transition-opacity duration-200 group-data-[controls=hidden]/viewer:pointer-events-none group-data-[controls=hidden]/viewer:opacity-0'

/** On touch screens a swipe steps; the buttons stay for screen readers and show while focused. */
const SWIPED = 'pointer-coarse:not-focus-within:sr-only'

/** The keys a focused video, the stack's strip and the names on the photo take for themselves. */
const TAKEN_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'Enter', ' '])

/** The original of an edited photo, which shows in its place while asked for. */
export interface Comparison {
  shown: boolean
  aspect: number
  full?: FullSize
  /** How it and the edited picture are cut from the photo. */
  cut: Cut
  editedCut: Cut
}

/** An asset beside the one shown, to step to. */
export type Neighbour = Pick<TimelineAsset, 'id' | 'thumbhash'>

/**
 * A photo or video from edge to edge over a glow of its colours, with its controls floating over it, and its
 * neighbours a key away. Once it closes, the grid under it brings the last asset shown into view.
 */
export function ViewerSurface({
  label,
  assetId,
  aspect,
  zoomable = false,
  mediaControls = false,
  player,
  original,
  comparison,
  tileId,
  ground,
  previous,
  next,
  onShow,
  onClose,
  onKey,
  badges,
  actions,
  menu,
  footer,
  note,
  panel,
  panelOpen = false,
  marks,
  tool,
  onToolCancel,
  children,
}: {
  label: string
  assetId: string
  /** The asset's width over its height as shown, when known before its image has loaded. */
  aspect?: number
  /** A photo zooms; a video does not. */
  zoomable?: boolean
  /** The asset has controls of its own at its foot, as a video does, which stay clear of the viewer's there. */
  mediaControls?: boolean
  /** The video, once it can play, which has keys and a double tap of its own. */
  player?: Pick<Player, 'onKey' | 'onDoubleTap'>
  /** The photo at its full size, which replaces the preview once zoomed past it. */
  original?: FullSize
  /** The other picture of the photo; the caller renders it among `children`. */
  comparison?: Comparison
  /** The asset the grid shows for it, which the grid brings into view once the viewer closes. */
  tileId: string
  /** The image whose colours make the ground. */
  ground: string
  /** The assets before and after it; absent at the ends and while they load. */
  previous?: Neighbour
  next?: Neighbour
  onShow: (id: string) => void
  onClose: () => void
  /** Keys of the viewer around the surface, which come before those that zoom; says whether it took the key. */
  onKey?: (event: KeyboardEvent) => boolean
  /** What the asset is, such as a Live Photo, beside the close button. */
  badges?: ReactNode
  /** The actions on the asset: at the top on wide screens, at the foot on phones. */
  actions?: ReactNode
  /** The context menu of the photo; without it, the browser's own menu stays. */
  menu?: EntryGroups
  /** Above the foot, such as the strip of a stack. */
  footer?: ReactNode
  /** Which picture of the photo shows; it stays while the controls hide. */
  note?: ReactNode
  /** Over the photo at its side from md up, under it on phones, while `panelOpen`. */
  panel?: ReactNode
  panelOpen?: boolean
  /** Over the photo and moving with it, such as the names of those in it. */
  marks?: (shown: ShownPhoto) => ReactNode
  /** Takes the stage for itself, such as to draw on the photo; the controls make room, and Escape cancels it. */
  tool?: (shown: ShownPhoto) => ReactNode
  onToolCancel?: () => void
  children: ReactNode
}) {
  const reveal = useContext(RevealContext)
  const popup = useRef<HTMLDivElement>(null)
  const [present, setPresent] = useState(false)
  const popupRef = useCallback((element: HTMLDivElement | null) => {
    popup.current = element
    if (element) setPresent(true)
  }, [])
  const controls = useControls(popup)
  const stage = useRef<HTMLDivElement>(null)
  const track = useRef<HTMLDivElement>(null)
  const frame = useRef<HTMLDivElement>(null)
  const photo = useRef<HTMLDivElement>(null)
  const groundLayer = useRef<HTMLDivElement>(null)
  const overlay = useRef<HTMLDivElement>(null)
  const panelLayer = useRef<HTMLDivElement>(null)
  const panelShown = usePanel(panelLayer, panelOpen)
  const actionsSlot = useRef<HTMLDivElement>(null)
  const footerSlot = useRef<HTMLDivElement>(null)
  const box = useSize(stage, present)
  const footing = useFooting(stage, actionsSlot, footerSlot, mediaControls && present)
  const room = box && { width: box.width, height: Math.max(box.height - footing, 0) }
  const loaded = useLoadedAspect(frame, assetId, present)
  const edited = aspect ?? loaded
  const shape = comparison?.shown ? comparison.aspect : edited
  const photoBox = shape && room ? boxOf(placement(FIT, { ...room, aspect: shape })) : undefined
  const zoomFrame = zoomable && shape && box ? { ...box, aspect: shape } : undefined
  const zoom = useZoom(
    stage,
    present,
    assetId,
    zoomFrame,
    tool !== undefined,
    comparison && {
      shown: comparison.shown,
      convert: (view, toOriginal) => {
        if (!box || !edited) return FIT
        const [from, to] = [
          { cut: comparison.editedCut, frame: { ...box, aspect: edited } },
          { cut: comparison.cut, frame: { ...box, aspect: comparison.aspect } },
        ] as const
        return toOriginal ? viewBetween(view, from, to) : viewBetween(view, to, from)
      },
    },
  )
  const zoomed = zoomFrame && zoomTransform(zoom.view, zoomFrame)
  const shown: ShownPhoto | undefined = zoomFrame && {
    photo: placement(zoom.view, zoomFrame),
    stage: { width: zoomFrame.width, height: zoomFrame.height },
    eased: zoom.eased,
  }
  const working = tool !== undefined && shown !== undefined
  // What had the focus may go, as a tool does or the name of a face that is none; the keys are the viewer's again.
  useEffect(() => {
    if (document.activeElement === document.body) popup.current?.focus()
  })
  const focusReturn = useFocusReturn(popup)
  const isDetailed = (full: FullSize | undefined) =>
    full !== undefined &&
    zoomFrame !== undefined &&
    needsOriginal(zoom.view, zoomFrame, full, window.devicePixelRatio || 1)
  const compares = comparison?.shown ?? false
  const leave = useTileMotion(
    { stage, frame, photo, ground: groundLayer, controls: overlay, panel: panelLayer },
    // It comes in once the stage is measured, which happens before it is painted.
    { tileId, photo: photoBox, present: box !== undefined, onClose },
  )

  // The whole photo goes back into its tile, so the zoom eases out as it goes.
  const close = (from?: Rect) => {
    zoom.reset()
    return leave(from)
  }

  const shownId = useRef(tileId)
  useEffect(() => {
    shownId.current = tileId
  }, [tileId])
  useEffect(() => () => reveal({ id: shownId.current }), [reveal])

  const slide = useRef<number>(undefined)
  const step = (towards: 'previous' | 'next') => {
    const target = towards === 'next' ? next : previous
    const width = stage.current?.clientWidth
    if (!target) return
    if (track.current && stage.current && width)
      slide.current = slideStart(towards, offsetOf(track.current, stage.current), width)
    onShow(target.id)
  }
  useLayoutEffect(() => {
    const from = slide.current
    slide.current = undefined
    const moving = track.current
    const sliding = stage.current
    if (!moving || !sliding) return
    for (const animation of moving.getAnimations()) animation.cancel()
    moving.style.removeProperty('transform')
    sliding.removeAttribute('data-sliding')
    if (from === undefined || reducedMotion()) return
    sliding.setAttribute('data-sliding', '')
    const motion = viewerMotion()
    void moving
      .animate([{ transform: `translateX(${from}px)` }, { transform: 'none' }], {
        duration: motion.slide,
        easing: motion.sliding,
      })
      .finished.then(
        () => sliding.removeAttribute('data-sliding'),
        () => undefined,
      )
  }, [assetId])

  // A tap waits to see whether a second makes it a double tap, which zooms a photo and jumps in a video at its sides.
  const firstTap = useRef<Sample>(undefined)
  const tapTimer = useRef<ReturnType<typeof setTimeout>>(undefined)
  useEffect(() => () => clearTimeout(tapTimer.current), [])
  const onTap = (tap: Sample) => {
    clearTimeout(tapTimer.current)
    const first = firstTap.current
    firstTap.current = undefined
    const jump = player && stage.current ? jumpAt(tap.x, stage.current.getBoundingClientRect()) : undefined
    if (!zoomFrame && !jump) {
      controls.report('tap')
    } else if (first && isDoubleTap(first, tap)) {
      if (player && jump) {
        player.onDoubleTap(jump)
        // Each further tap jumps on.
        firstTap.current = tap
      } else zoom.toggle({ clientX: tap.x, clientY: tap.y })
    } else {
      firstTap.current = tap
      tapTimer.current = setTimeout(() => {
        firstTap.current = undefined
        controls.report('tap')
      }, DOUBLE_TAP_MS)
    }
  }

  const swipe = useSwipe(
    { stage, track, frame, ground: groundLayer, controls: overlay },
    {
      swipes: !zoom.zoomed,
      previous: previous !== undefined,
      next: next !== undefined,
      onStep: step,
      onDismiss: () => {
        const from = stage.current && frame.current && relativeTo(stage.current, frame.current)
        void close(from ?? undefined)
      },
      onTap,
    },
  )

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey) return
    // Keys in a dialog or menu over the viewer reach it through React's portals; they are not the viewer's.
    if (!(event.target instanceof Node) || !popup.current?.contains(event.target)) return
    if (event.ctrlKey || event.metaKey) {
      const field = event.target instanceof Element && event.target.closest('[role="menu"], input, textarea')
      if (!working && !field && onKey?.(event)) event.preventDefault()
      return
    }
    controls.report('key')
    if (working) {
      if (zoom.onKey(event)) event.preventDefault()
      return
    }
    // Keys in an open menu or a field belong to it, and the stack's strip moves between its assets.
    if (event.target instanceof Element && event.target.closest('[role="menu"], input, textarea')) return
    if (player?.onKey(event)) {
      event.preventDefault()
      return
    }
    if (menu && !event.defaultPrevented && isMenuKey(event)) {
      event.preventDefault()
      if (photo.current) openContextMenu(photo.current)
      return
    }
    if (
      event.target instanceof Element &&
      event.target.closest('video, [data-stack-strip], [data-face-tags]') &&
      TAKEN_KEYS.has(event.key)
    )
      return
    if (event.key === 'ArrowLeft') step('previous')
    else if (event.key === 'ArrowRight') step('next')
    else if (!onKey?.(event) && !zoom.onKey(event)) return
    event.preventDefault()
  }

  return (
    <DialogPrimitive.Root
      open
      onOpenChange={(open) => {
        if (open) return
        if (working) onToolCancel?.()
        else void close()
      }}
    >
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          ref={popupRef}
          aria-label={label}
          // On the popup itself, the arrow keys and Escape work at once; a focused button would show its tooltip first.
          initialFocus={popup}
          finalFocus={false}
          onKeyDownCapture={(event) => {
            // The controls of a focused video would jump as well, whatever becomes of the key later.
            if (event.altKey || !(event.target instanceof HTMLMediaElement) || !player?.onKey(event)) return
            event.preventDefault()
            event.stopPropagation()
          }}
          onKeyDown={onKeyDown}
          {...focusReturn}
          onPointerMove={(event) => event.pointerType !== 'touch' && controls.report('move')}
          data-controls={controls.shown ? 'shown' : 'hidden'}
          data-panel={panelOpen ? 'open' : undefined}
          className="group/viewer fixed inset-0 z-50 flex flex-col overflow-hidden text-foreground outline-none data-[controls=hidden]:cursor-none md:flex-row"
        >
          <Ground ref={groundLayer} image={ground} />
          <DialogPrimitive.Title className="sr-only">{label}</DialogPrimitive.Title>
          <div className="relative min-h-0 min-w-0 flex-1">
            <StageArea
              ref={stage}
              menu={menu}
              menuDisabled={working}
              onMenuOpen={swipe.cancel}
              data-viewer-stage
              data-zoomed={zoom.zoomed ? '' : undefined}
              className="group/stage absolute inset-0 touch-none select-none data-[sliding]:overflow-hidden data-[zoomed]:cursor-grab data-[zoomed]:overflow-hidden data-[zoomed]:active:cursor-grabbing"
              onPointerDown={(event) => {
                // Those in a menu or dialog of the marks reach the stage through React's portals.
                if (!(event.target instanceof Node) || !stage.current?.contains(event.target)) return
                zoom.onPointerDown(event)
                if (!working) swipe.onPointerDown(event)
              }}
              onPointerMove={(event) => {
                // A finger held on a text selects it, which moves nothing.
                if (event.pointerType === 'touch' && getSelection()?.isCollapsed === false) {
                  zoom.onPointerEnd(event)
                  swipe.cancel()
                  return
                }
                zoom.onPointerMove(event)
                swipe.onPointerMove(event)
              }}
              onPointerUp={(event) => {
                zoom.onPointerEnd(event)
                swipe.onPointerUp(event)
              }}
              onPointerCancel={(event) => {
                zoom.onPointerEnd(event)
                swipe.onPointerCancel(event)
              }}
              onLostPointerCapture={zoom.onPointerEnd}
              onDoubleClick={(event) => {
                if (!working && event.target instanceof Element && isPhoto(stage.current, event.target))
                  zoom.onDoubleClick(event)
              }}
            >
              <div ref={track} className="absolute inset-0">
                {previous && <Beside asset={previous} offset={-1} />}
                <div
                  ref={frame}
                  className="absolute inset-0 origin-top-left data-[morphing]:overflow-hidden"
                  style={
                    photoBox && { left: photoBox.x, top: photoBox.y, width: photoBox.width, height: photoBox.height }
                  }
                >
                  <div ref={photo} className="size-full">
                    <div
                      data-viewer-zoom
                      className={cn(
                        'relative size-full origin-top-left',
                        zoom.eased && 'transition-transform duration-300',
                      )}
                      style={
                        zoom.zoomed && zoomed
                          ? { transform: `translate(${zoomed.x}px, ${zoomed.y}px) scale(${zoomed.scale})` }
                          : undefined
                      }
                    >
                      {children}
                      {original && (
                        <Original key={original.url} photo={original} wanted={!compares && isDetailed(original)} />
                      )}
                      {comparison?.full && (
                        <Original
                          key={comparison.full.url}
                          photo={comparison.full}
                          wanted={compares && isDetailed(comparison.full)}
                        />
                      )}
                    </div>
                  </div>
                  {marks && shown && photoBox && (
                    // Laid out in the stage's pixels, so what is on the photo keeps its size at any zoom.
                    <div
                      className="pointer-events-none absolute isolate size-0 in-data-[morphing]:invisible"
                      style={{ left: -photoBox.x, top: -photoBox.y }}
                    >
                      {marks(shown)}
                    </div>
                  )}
                </div>
                {next && <Beside asset={next} offset={1} />}
              </div>
              {working && tool(shown)}
            </StageArea>
            {note && (
              <div className="pointer-events-none absolute inset-x-0 top-16 flex justify-center px-3 md:group-data-[panel=open]/viewer:pr-86 lg:group-data-[panel=open]/viewer:pr-102">
                {note}
              </div>
            )}
            {/* From md up the info floats over the photo at its side; the controls keep clear of its width and insets. */}
            <div
              ref={overlay}
              inert={working}
              onFocus={(event) => event.target.matches(':focus-visible') && controls.report('focus')}
              className="pointer-events-none absolute inset-0 grid inert:invisible grid-cols-[auto_1fr_auto] grid-rows-[auto_1fr_auto_auto] gap-2 p-3 md:group-data-[panel=open]/viewer:pr-86 lg:group-data-[panel=open]/viewer:pr-102 [grid-template-areas:'close_badges_badges'_'previous_._next'_'footer_footer_footer'_'actions_actions_actions'] sm:[grid-template-areas:'close_badges_actions'_'previous_._next'_'footer_footer_footer'_'._._.']"
            >
              <div data-viewer-control className={`${CONTROL} flex [grid-area:close]`}>
                <ToolbarButton label={m.ui_close()} onClick={() => void close()} className={GLASS}>
                  <XIcon />
                </ToolbarButton>
              </div>
              {badges && (
                <div
                  data-viewer-control
                  className={`${CONTROL} flex max-w-full min-w-0 items-center gap-2 justify-self-start [grid-area:badges]`}
                >
                  {badges}
                </div>
              )}
              <div
                ref={actionsSlot}
                data-viewer-control
                className={`${CONTROL} flex justify-self-center [grid-area:actions] sm:justify-self-end`}
              >
                {actions}
              </div>
              <div data-viewer-control className={`${CONTROL} ${SWIPED} flex self-center [grid-area:previous]`}>
                <ToolbarButton
                  label={m.viewer_previous()}
                  shortcut="ArrowLeft"
                  disabled={!previous}
                  onClick={() => step('previous')}
                  className={`${GLASS} disabled:opacity-0`}
                >
                  <ChevronLeftIcon />
                </ToolbarButton>
              </div>
              <div
                data-viewer-control
                className={`${CONTROL} ${SWIPED} flex self-center justify-self-end [grid-area:next]`}
              >
                <ToolbarButton
                  label={m.viewer_next()}
                  shortcut="ArrowRight"
                  disabled={!next}
                  onClick={() => step('next')}
                  className={`${GLASS} disabled:opacity-0`}
                >
                  <ChevronRightIcon />
                </ToolbarButton>
              </div>
              <div
                ref={footerSlot}
                data-viewer-control
                className={`${CONTROL} flex min-w-0 justify-self-center [grid-area:footer]`}
              >
                {footer}
              </div>
            </div>
          </div>
          {panelShown && (
            <div
              ref={panelLayer}
              className="flex max-h-[55%] min-h-0 shrink-0 flex-col md:pointer-events-none md:absolute md:inset-y-3 md:right-3 md:max-h-none md:w-80 lg:w-96"
            >
              {panel}
            </div>
          )}
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}

/** The area of the photo; a right click or a long press on it opens `menu`. */
function StageArea({
  menu,
  menuDisabled,
  onMenuOpen,
  ...props
}: ComponentProps<'div'> & {
  menu: EntryGroups | undefined
  menuDisabled: boolean
  onMenuOpen: () => void
}) {
  if (menu === undefined) return <div {...props} />
  return (
    <ContextMenu
      disabled={menuDisabled}
      onOpenChange={(open, { event }) => {
        if (!open) return
        onMenuOpen()
        if (isTouch(event)) swallowLift()
      }}
    >
      <ContextMenuTrigger render={<div {...props} />} />
      <ContextMenuContent className={MENU_WIDTH}>
        <MenuEntries kind="context" groups={menu} />
      </ContextMenuContent>
    </ContextMenu>
  )
}

/**
 * The photo at its full size over its preview, loaded once it is `wanted` and shown once decoded while it is: zoomed
 * out, it gives way to what moves under it, such as a Live Photo's motion.
 */
function Original({ photo, wanted }: { photo: PhotoFile; wanted: boolean }) {
  const [state, setState] = useState<'idle' | 'loading' | 'shown' | 'failed'>('idle')
  // Once asked for, it stays, so zooming out and in again does not load it twice.
  if (wanted && state === 'idle') setState('loading')
  const { url } = useReadable(photo, state !== 'idle')
  if (!url || state === 'failed') return null
  return (
    <img
      src={url}
      alt=""
      draggable={false}
      decoding="async"
      onLoad={(event) => {
        // A large original paints blank until decoded; the preview stays under it until then.
        void event.currentTarget.decode().then(
          () => setState('shown'),
          () => setState('shown'),
        )
      }}
      onError={() => setState('failed')}
      data-shown={state === 'shown' && wanted ? '' : undefined}
      className="absolute inset-0 size-full object-contain opacity-0 data-[shown]:opacity-100"
    />
  )
}

/**
 * Whether the panel is there: while `open`, and once closed for as long as it takes to leave. It slides in from and
 * out towards the side it is at, which is the foot on phones.
 */
function usePanel(layer: RefObject<HTMLElement | null>, open: boolean) {
  const [there, setThere] = useState(open)
  if (open && !there) setThere(true)
  useLayoutEffect(() => {
    const element = layer.current
    if (!element) return
    const motion = viewerMotion()
    const away = getComputedStyle(element).position === 'absolute' ? 'translateX(2rem)' : 'translateY(2rem)'
    const frames = [
      { opacity: 0, transform: away },
      { opacity: 1, transform: 'none' },
    ]
    const slide = element.animate(open ? frames : frames.toReversed(), {
      duration: reducedMotion() ? 0 : motion.fade,
      easing: motion.standard,
      fill: open ? 'none' : 'forwards',
    })
    void slide.finished.then(
      () => {
        if (!open) setThere(false)
      },
      () => undefined,
    )
    return () => slide.cancel()
  }, [layer, open])
  return there
}

/** A neighbour beside the photo, out of sight until the photo slides. */
function Beside({ asset, offset }: { asset: Neighbour; offset: -1 | 1 }) {
  const urls = useMediaUrls()
  return (
    <img
      src={urls.preview(asset.id, asset.thumbhash)}
      alt=""
      draggable={false}
      // Out of sight, it is not painted, so it would only be decoded once it slides in.
      onLoad={(event) => void event.currentTarget.decode().catch(() => undefined)}
      className="invisible absolute inset-0 size-full object-contain group-data-[sliding]/stage:visible"
      style={{ transform: `translateX(calc(${offset} * (100% + ${SLIDE_GAP}px)))` }}
    />
  )
}

const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** Whether `target` is the photo in `stage`, not a button over it or something in a menu or dialog of one. */
const isPhoto = (stage: HTMLElement | null, target: Element) =>
  stage !== null && stage.contains(target) && target.closest('button, a') === null

/** Where `element` is, as it is moved, in the stage. */
function relativeTo(stage: HTMLElement, element: HTMLElement): Rect {
  const origin = stage.getBoundingClientRect()
  const rect = element.getBoundingClientRect()
  return { x: rect.left - origin.left, y: rect.top - origin.top, width: rect.width, height: rect.height }
}

const boxOf = ({ left, top, width, height }: { left: number; top: number; width: number; height: number }) => ({
  x: left,
  y: top,
  width,
  height,
})

/**
 * How far up from the foot of `stage` the controls in the `actions` and `footer` slots reach while `clear` asks for
 * it; on wide screens the actions are at the top, which does not count.
 */
function useFooting(
  stage: RefObject<HTMLElement | null>,
  actions: RefObject<HTMLElement | null>,
  footer: RefObject<HTMLElement | null>,
  clear: boolean,
) {
  const [footing, setFooting] = useState(0)
  useLayoutEffect(() => {
    const area = stage.current
    const slots = [actions.current, footer.current].filter((slot) => slot !== null)
    if (!clear || !area) return
    const measure = () => {
      const bounds = area.getBoundingClientRect()
      const reach = slots
        .map((slot) => slot.getBoundingClientRect())
        .filter((rect) => rect.height > 0 && rect.top > bounds.top + bounds.height / 2)
        .map((rect) => bounds.bottom - rect.top)
      setFooting(Math.max(0, ...reach))
    }
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(area)
    for (const slot of slots) observer.observe(slot)
    return () => observer.disconnect()
  }, [stage, actions, footer, clear])
  return clear ? footing : 0
}

/** The proportions of the first image of the asset that loads in `element`, which is there once `present`. */
function useLoadedAspect(element: RefObject<HTMLElement | null>, assetId: string, present: boolean) {
  const [loaded, setLoaded] = useState<{ assetId: string; aspect: number }>()
  useEffect(() => {
    const target = element.current
    if (!target) return
    const take = (image: EventTarget | null) => {
      if (
        image instanceof HTMLImageElement &&
        image.dataset.viewerOriginal === undefined &&
        image.naturalWidth > 0 &&
        image.naturalHeight > 0
      )
        setLoaded((current) =>
          current?.assetId === assetId ? current : { assetId, aspect: image.naturalWidth / image.naturalHeight },
        )
    }
    // `load` does not bubble; React only hears it on the image itself.
    const onLoad = (event: Event) => take(event.target)
    target.addEventListener('load', onLoad, true)
    // An image from the cache may have loaded before this listens.
    for (const image of target.querySelectorAll('img')) if (image.complete) take(image)
    return () => target.removeEventListener('load', onLoad, true)
  }, [element, assetId, present])
  return loaded?.assetId === assetId ? loaded.aspect : undefined
}

/** Shows the controls on activity and hides them once the pointer rests, unless the user is at one of them. */
function useControls(popup: RefObject<HTMLElement | null>) {
  const [controls, setControls] = useState(() => initialControls(window.matchMedia('(hover: none)').matches))
  const latest = useRef(controls)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)

  const report = useCallback(
    function report(event: ControlsEvent) {
      const held = event === 'idle' && popup.current?.querySelector(HELD_CONTROL) != null
      const next = nextControls(latest.current, event, held)
      latest.current = next
      setControls(next)
      clearTimeout(timer.current)
      if (hidesWhenIdle(next)) timer.current = setTimeout(() => report('idle'), IDLE_MS)
    },
    [popup],
  )
  useEffect(() => {
    if (hidesWhenIdle(latest.current)) timer.current = setTimeout(() => report('idle'), IDLE_MS)
    return () => clearTimeout(timer.current)
  }, [report])
  return { shown: controls.shown, report }
}
