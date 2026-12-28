import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { XIcon } from 'lucide-react'
import { type KeyboardEvent, type Ref, type SetStateAction, useCallback, useRef, useState } from 'react'

import { Spinner } from '@/components/ui/spinner'
import { ZoomControls } from '@/components/zoom/zoom-controls'
import { type PanePicture, ZoomPane } from '@/components/zoom/zoom-pane'
import { useSize } from '@/hooks/use-size'
import { changeView, lead, type LinkedView, viewOf, WHOLE } from '@/lib/linked-zoom'
import type { Cut, Placed } from '@/lib/picture-cut'
import { isShortcut } from '@/lib/shortcuts'
import { actualScale, closeUpOf, FIT, fitsStacked, type Frame, type View, zoomBy, zoomOfKey } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

import { ToolbarButton } from './toolbar-button'

export const SIDE_BY_SIDE_KEY = 'Shift+O'

const PANE = 'relative min-h-0 min-w-0 bg-background'
const NAME =
  'pointer-events-none absolute top-2 left-2 rounded-full bg-scrim px-2.5 py-1 text-xs font-semibold text-scrim-foreground backdrop-blur-sm'

interface Compared {
  /** With how it and the edited picture lie in the photo; missing until it has loaded. */
  original: { picture: PanePicture; cut: Cut; editedCut: Cut } | undefined
  edited: PanePicture
  /** Whether the original cannot be shown. */
  failed: boolean
}

interface Handlers {
  onClose: () => void
  /** Keys of the viewer that hold here too, before those that zoom; says whether it took the key. */
  onKey: (event: KeyboardEvent) => boolean
}

/**
 * A photo as it was taken beside the same photo edited, on the whole screen: zoomed and panned together, both show the
 * same part. They are above each other where that shows them larger, as on a phone.
 */
export function SideBySide({ open, onClose, onKey, ...pictures }: Compared & Handlers & { open: boolean }) {
  const content = useRef<HTMLDivElement>(null)
  return (
    <DialogPrimitive.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Popup
          initialFocus={content}
          className="fixed inset-0 z-50 bg-background text-foreground outline-none motion-safe:animate-in motion-safe:fade-in-0"
        >
          <Panes ref={content} onClose={onClose} onKey={onKey} {...pictures} />
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}

function Panes({ ref, original, edited, failed, onClose, onKey }: Compared & Handlers & { ref: Ref<HTMLDivElement> }) {
  const panes = useRef<HTMLDivElement>(null)
  const room = useSize(panes)
  const [frames, setFrames] = useState<{ original?: Frame; edited?: Frame }>({})
  const [linked, setLinked] = useState<LinkedView>(WHOLE)
  const onOriginalFrame = useCallback((frame: Frame) => setFrames((current) => ({ ...current, original: frame })), [])
  const onEditedFrame = useCallback((frame: Frame) => setFrames((current) => ({ ...current, edited: frame })), [])

  const placed = original &&
    frames.original &&
    frames.edited && {
      original: { cut: original.cut, frame: frames.original },
      edited: { cut: original.editedCut, frame: frames.edited },
    }
  const change = (pane: Placed, other: Placed, next: (view: View) => View) =>
    setLinked((current) => changeView(current, pane, other, next))
  const linkedPane = (pane: Placed | undefined, other: Placed | undefined) => ({
    view: pane && other ? viewOf(linked, pane, other) : FIT,
    setView: (next: SetStateAction<View>) => {
      if (pane && other) change(pane, other, typeof next === 'function' ? next : () => next)
    },
  })

  // The keys zoom by the picture that fits larger, whose scale the controls name.
  const [larger, smaller] =
    placed && lead(placed.edited, placed.original) > 0
      ? [placed.original, placed.edited]
      : [placed?.edited, placed?.original]
  const zoom = (next: (view: View, frame: Frame) => View) => {
    if (larger && smaller) change(larger, smaller, (view) => next(view, larger.frame))
  }

  const actual = larger ? actualScale(larger.frame, larger.cut.width, window.devicePixelRatio || 1) : 1

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return
    if (!onKey(event)) {
      const next = zoomOfKey(event, closeUpOf(actual))
      if (next) zoom(next)
      else if (isShortcut(event, SIDE_BY_SIDE_KEY)) onClose()
      else return
    }
    event.preventDefault()
  }

  const aspect = ({ pixels }: PanePicture) => (pixels.height > 0 ? pixels.width / pixels.height : 1)
  const stacked = room && fitsStacked(room, [aspect(original?.picture ?? edited), aspect(edited)])

  return (
    <div ref={ref} tabIndex={-1} onKeyDown={onKeyDown} className="flex size-full flex-col overflow-hidden outline-none">
      <header className="flex shrink-0 items-center gap-1 border-b px-2 py-2 sm:gap-2 sm:px-3">
        <ToolbarButton label={m.ui_close()} onClick={onClose}>
          <XIcon />
        </ToolbarButton>
        <DialogPrimitive.Title className="min-w-0 flex-1 truncate px-1 font-medium">
          {m.viewer_side_by_side_title()}
        </DialogPrimitive.Title>
        {larger && smaller && (
          <ZoomControls
            scale={viewOf(linked, larger, smaller).scale}
            actual={actual}
            onZoom={(factor) => zoom((view, frame) => zoomBy(view, frame, factor))}
            onReset={() => setLinked(WHOLE)}
          />
        )}
      </header>
      <div
        ref={panes}
        data-stacked={stacked ? '' : undefined}
        className="grid min-h-0 flex-1 grid-cols-2 gap-px bg-border data-[stacked]:grid-cols-1 data-[stacked]:grid-rows-2"
      >
        <div className={PANE}>
          {original ? (
            <ZoomPane
              key={original.picture.preview}
              picture={original.picture}
              {...linkedPane(placed?.original, placed?.edited)}
              onFrame={onOriginalFrame}
              label={m.viewer_original()}
            />
          ) : (
            <div className="flex size-full items-center justify-center p-4">
              {failed ? (
                <p role="alert" className="text-center text-pretty text-muted-foreground">
                  {m.viewer_original_unshowable()}
                </p>
              ) : (
                <Spinner className="size-6 text-muted-foreground" />
              )}
            </div>
          )}
          <p aria-hidden className={NAME}>
            {m.viewer_original()}
          </p>
        </div>
        <div className={PANE}>
          <ZoomPane
            key={edited.preview}
            picture={edited}
            {...linkedPane(placed?.edited, placed?.original)}
            onFrame={onEditedFrame}
            label={m.viewer_edited()}
          />
          <p aria-hidden className={NAME}>
            {m.viewer_edited()}
          </p>
        </div>
      </div>
    </div>
  )
}
