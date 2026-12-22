import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { ChevronLeftIcon, ChevronRightIcon, XIcon } from 'lucide-react'
import {
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
} from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { RevealContext } from '@/components/timeline/reveal'
import { m } from '@/paraglide/messages'

import { type ControlsEvent, HELD_CONTROL, hidesWhenIdle, IDLE_MS, initialControls, nextControls } from './controls'
import { isTap, type Sample } from './gestures'
import { Ground } from './ground'
import { GLASS, ToolbarButton } from './toolbar-button'

/** A group of controls floating over the photo, which hides with the others. */
export const CONTROL =
  'pointer-events-auto transition-opacity duration-200 group-data-[controls=hidden]/viewer:pointer-events-none group-data-[controls=hidden]/viewer:opacity-0'

/** The keys the stack's strip takes for itself. */
const STRIP_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'Enter', ' '])

/**
 * A photo or video from edge to edge over a glow of its colours, with its controls floating over it, and its
 * neighbours a key away. Once it closes, the grid under it brings the last asset shown into view.
 */
export function ViewerSurface({
  label,
  tileId,
  ground,
  previous,
  next,
  onShow,
  onClose,
  onKey,
  badges,
  actions,
  info,
  footer,
  panel,
  children,
}: {
  label: string
  /** The asset the grid shows for it, which the grid brings into view once the viewer closes. */
  tileId: string
  /** The image whose colours make the ground. */
  ground: string
  /** The ids of the assets before and after it; absent at the ends and while they load. */
  previous?: string
  next?: string
  onShow: (id: string) => void
  onClose: () => void
  /** Keys of the viewer around the surface; says whether it took the key. */
  onKey?: (event: KeyboardEvent) => boolean
  /** What the asset is, such as a Live Photo, beside the close button. */
  badges?: ReactNode
  /** The actions on the asset: at the top on wide screens, at the foot on phones. */
  actions?: ReactNode
  /** The button that shows the info panel. */
  info?: ReactNode
  /** Above the foot, such as the strip of a stack. */
  footer?: ReactNode
  /** Beside the photo from md up, under it on phones. */
  panel?: ReactNode
  children: ReactNode
}) {
  const reveal = useContext(RevealContext)
  const urls = useMediaUrls()
  const popup = useRef<HTMLDivElement>(null)
  const controls = useControls(popup)

  const shownId = useRef(tileId)
  useEffect(() => {
    shownId.current = tileId
  }, [tileId])
  useEffect(() => () => reveal({ id: shownId.current }), [reveal])

  useEffect(() => {
    for (const neighbour of [previous, next]) {
      if (neighbour) new Image().src = urls.preview(neighbour)
    }
  }, [previous, next, urls])

  const show = (target: string | undefined) => {
    if (target) onShow(target)
  }

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    controls.report('key')
    // A focused video takes the arrow keys and space for itself.
    if (event.target instanceof HTMLMediaElement) return
    // Keys in an open menu or a field belong to it, and the stack's strip moves between its assets.
    if (event.target instanceof Element && event.target.closest('[role="menu"], input, textarea')) return
    if (event.target instanceof Element && event.target.closest('[data-stack-strip]') && STRIP_KEYS.has(event.key))
      return
    if (event.key === 'ArrowLeft') show(previous)
    else if (event.key === 'ArrowRight') show(next)
    else if (!onKey?.(event)) return
    event.preventDefault()
  }

  const touch = useRef<Sample>(undefined)
  const sample = (event: PointerEvent): Sample => ({ x: event.clientX, y: event.clientY, time: event.timeStamp })
  const onPointerDown = (event: PointerEvent) => {
    touch.current = event.pointerType === 'touch' && event.isPrimary ? sample(event) : undefined
  }
  const onPointerUp = (event: PointerEvent) => {
    if (touch.current && event.isPrimary && isTap(touch.current, sample(event))) controls.report('tap')
    touch.current = undefined
  }

  return (
    <DialogPrimitive.Root open onOpenChange={(open) => !open && onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          ref={popup}
          aria-label={label}
          // On the popup itself, the arrow keys and Escape work at once; a focused button would show its tooltip first.
          initialFocus={popup}
          finalFocus={false}
          onKeyDown={onKeyDown}
          onPointerMove={(event) => event.pointerType !== 'touch' && controls.report('move')}
          data-controls={controls.shown ? 'shown' : 'hidden'}
          className="group/viewer fixed inset-0 z-50 flex flex-col overflow-hidden text-foreground outline-none data-[controls=hidden]:cursor-none md:flex-row"
        >
          <Ground image={ground} />
          <DialogPrimitive.Title className="sr-only">{label}</DialogPrimitive.Title>
          <div className="relative min-h-0 min-w-0 flex-1">
            <div
              data-viewer-stage
              className="absolute inset-0 touch-none"
              onPointerDown={onPointerDown}
              onPointerUp={onPointerUp}
            >
              {children}
            </div>
            <div
              onFocus={(event) => event.target.matches(':focus-visible') && controls.report('focus')}
              className="pointer-events-none absolute inset-0 grid grid-cols-[auto_1fr_auto] grid-rows-[auto_1fr_auto_auto] gap-2 p-3 [grid-template-areas:'close_badges_info'_'previous_._next'_'footer_footer_footer'_'actions_actions_actions'] sm:grid-cols-[auto_1fr_auto_auto] sm:[grid-template-areas:'close_badges_actions_info'_'previous_._._next'_'footer_footer_footer_footer'_'._._._.']"
            >
              <div data-viewer-control className={`${CONTROL} flex [grid-area:close]`}>
                <ToolbarButton label={m.ui_close()} onClick={onClose} className={GLASS}>
                  <XIcon />
                </ToolbarButton>
              </div>
              {badges && (
                <div
                  data-viewer-control
                  className={`${CONTROL} flex min-w-0 items-center gap-2 justify-self-start [grid-area:badges]`}
                >
                  {badges}
                </div>
              )}
              {actions && (
                <div
                  data-viewer-control
                  className={`${CONTROL} flex justify-self-center [grid-area:actions] sm:justify-self-end`}
                >
                  {actions}
                </div>
              )}
              {info && (
                <div data-viewer-control className={`${CONTROL} flex [grid-area:info]`}>
                  {info}
                </div>
              )}
              <div
                data-viewer-control
                className={`${CONTROL} flex self-center [grid-area:previous] pointer-coarse:hidden`}
              >
                <ToolbarButton
                  label={m.viewer_previous()}
                  shortcut={{ key: 'ArrowLeft', hint: '←' }}
                  disabled={!previous}
                  onClick={() => show(previous)}
                  className={GLASS}
                >
                  <ChevronLeftIcon />
                </ToolbarButton>
              </div>
              <div data-viewer-control className={`${CONTROL} flex self-center [grid-area:next] pointer-coarse:hidden`}>
                <ToolbarButton
                  label={m.viewer_next()}
                  shortcut={{ key: 'ArrowRight', hint: '→' }}
                  disabled={!next}
                  onClick={() => show(next)}
                  className={GLASS}
                >
                  <ChevronRightIcon />
                </ToolbarButton>
              </div>
              {footer && (
                <div data-viewer-control className={`${CONTROL} flex min-w-0 justify-self-center [grid-area:footer]`}>
                  {footer}
                </div>
              )}
            </div>
          </div>
          {panel}
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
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
