import { Dialog as DialogPrimitive } from '@base-ui/react/dialog'
import { type ReactNode, useCallback, useContext, useRef, useState } from 'react'

import { RevealContext } from '@/components/timeline/reveal'
import type { TileOpen } from '@/components/timeline/tile'

import { Player } from './player'
import { type Shown, SlidesOf } from './slides'
import { useFullScreen } from './use-full-screen'

/**
 * A slideshow of the photos and videos of a place; `dialog` must stay rendered. `start` belongs into a click or a key
 * press, which browsers want for the full screen. `onEnd` gets the asset shown last; without it, the grid the
 * slideshow is over brings that one into view.
 */
export function useSlideshow(
  of: TileOpen,
  onEnd?: (id: string) => void,
): { start: (shown?: Shown) => void; dialog: ReactNode } {
  const reveal = useContext(RevealContext)
  const stage = useRef<HTMLDivElement>(null)
  const last = useRef<string>(undefined)
  const [shown, setShown] = useState<Shown>({})
  const [open, setOpen] = useState(false)
  const close = () => {
    setOpen(false)
    if (last.current === undefined) return
    if (onEnd) onEnd(last.current)
    else reveal({ id: last.current })
  }
  const screen = useFullScreen(open, close)
  const onShow = useCallback((id: string) => {
    last.current = id
  }, [])

  return {
    start: (next = {}) => {
      last.current = undefined
      // A video in the viewer under it would go on.
      for (const video of document.querySelectorAll('video')) video.pause()
      setShown(next)
      setOpen(true)
      screen.enter()
    },
    dialog: (
      <DialogPrimitive.Root open={open} onOpenChange={(next) => !next && close()}>
        <DialogPrimitive.Portal>
          <DialogPrimitive.Popup
            initialFocus={stage}
            // Dark in both themes: nothing beside the photo is to be brighter than it.
            className="dark fixed inset-0 z-50 bg-viewer text-foreground outline-none"
          >
            <SlidesOf of={of} shown={shown}>
              {(slides) => <Player {...slides} from={shown.from} stage={stage} onShow={onShow} onClose={close} />}
            </SlidesOf>
          </DialogPrimitive.Popup>
        </DialogPrimitive.Portal>
      </DialogPrimitive.Root>
    ),
  }
}
