import { type RefObject, useContext, useEffect, useLayoutEffect, useRef } from 'react'

import { RevealContext } from '@/components/timeline/reveal'

import { easeOutQuart, easeOutQuint, morphFrames, type Rect, transitionFor, viewerMotion } from './motion'

/** The parts of the viewer that move as it comes and goes. */
export interface MovingParts {
  /** Where the photo is laid out; the boxes below are relative to it. */
  stage: RefObject<HTMLElement | null>
  /** The photo's box, which moves and stretches; its child, which keeps the photo in proportion. */
  frame: RefObject<HTMLElement | null>
  photo: RefObject<HTMLElement | null>
  ground: RefObject<HTMLElement | null>
  controls: RefObject<HTMLElement | null>
  /** Beside the photo, such as the info; it goes with the ground. */
  panel: RefObject<HTMLElement | null>
}

/** The grid lays out this many frames at most before the revealed tile is in place. */
const REVEAL_FRAMES = 8

const reducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

const tileOf = (id: string) => document.querySelector<HTMLElement>(`[data-asset-id="${CSS.escape(id)}"]`) ?? undefined

const relativeTo = (stage: HTMLElement, rect: { left: number; top: number; width: number; height: number }) => {
  const origin = stage.getBoundingClientRect()
  return { x: rect.left - origin.left, y: rect.top - origin.top, width: rect.width, height: rect.height }
}

/** Where the photo can be seen: the stage, which ends where a panel beside it begins. */
const boundsOf = (stage: HTMLElement) => relativeTo(stage, stage.getBoundingClientRect())

/** Ends what is moving and puts the tile and the photo's box back as they were. */
function settle(
  animations: RefObject<Animation[]>,
  tile: RefObject<HTMLElement | undefined>,
  frame: RefObject<HTMLElement | null>,
) {
  for (const animation of animations.current) animation.cancel()
  animations.current = []
  tile.current?.style.removeProperty('visibility')
  tile.current = undefined
  frame.current?.removeAttribute('data-morphing')
}

const nextFrame = () => new Promise((resolve) => requestAnimationFrame(resolve))

/**
 * Grows the photo out of its tile in the grid as the viewer opens and shrinks it back into the tile as it closes,
 * after the grid has brought the tile into view; it fades where there is no tile on screen. `photo` is the photo's
 * box, `undefined` while its proportions are unknown; `present` says the viewer is in the document, which a
 * portal puts it in a moment after it renders. Returns `close`, which ends with `onClose`; the photo shrinks from
 * `from` when a swipe moved it there.
 */
export function useTileMotion(
  parts: MovingParts,
  {
    tileId,
    photo,
    present,
    onClose,
  }: { tileId: string; photo: Rect | undefined; present: boolean; onClose: () => void },
) {
  const reveal = useContext(RevealContext)
  const latest = useRef({ tileId, photo, onClose })
  useLayoutEffect(() => {
    latest.current = { tileId, photo, onClose }
  })
  const animations = useRef<Animation[]>([])
  const hiddenTile = useRef<HTMLElement>(undefined)
  const closing = useRef(false)
  const opened = useRef(false)

  const showTile = () => {
    hiddenTile.current?.style.removeProperty('visibility')
    hiddenTile.current = undefined
  }
  const stop = () => settle(animations, hiddenTile, parts.frame)
  useEffect(() => () => settle(animations, hiddenTile, parts.frame), [parts.frame])

  /** Plays the viewer's coming or going, through the tile when `morph` says how; resolves once it is over. */
  const play = (
    opening: boolean,
    morph?: { from: Rect; to: Rect; photo: Rect; tile: HTMLElement },
  ): Promise<boolean> => {
    const { frame, photo, ground, controls, panel } = parts
    const motion = viewerMotion()
    const duration = morph ? (opening ? motion.open : motion.close) : motion.fade
    const fill = opening ? 'backwards' : 'forwards'
    // Going, they leave from wherever a swipe down left them.
    const appearing = opening ? [{ opacity: 0 }, { opacity: 1 }] : [{ opacity: 0 }]
    const started: (Animation | undefined)[] = [
      ground.current?.animate(appearing, { duration: motion.ground, easing: motion.standard, fill }),
      panel.current?.animate(appearing, { duration: motion.ground, easing: motion.standard, fill }),
      controls.current?.animate(appearing, {
        duration: opening ? motion.fade : motion.leave,
        delay: opening ? duration / 2 : 0,
        easing: motion.standard,
        fill,
      }),
    ]
    if (morph) {
      const frames = morphFrames(morph.from, morph.to, morph.photo, opening ? easeOutQuint : easeOutQuart)
      morph.tile.style.visibility = 'hidden'
      hiddenTile.current = morph.tile
      frame.current?.setAttribute('data-morphing', '')
      started.push(
        frame.current?.animate(frames.frame, { duration, fill }),
        photo.current?.animate(frames.photo, { duration, fill }),
      )
    } else {
      const shown = { opacity: 1, transform: 'none' }
      const away = { opacity: 0, transform: 'scale(0.96)' }
      started.push(
        frame.current?.animate(opening ? [away, shown] : [away], {
          duration,
          easing: motion.standard,
          fill,
        }),
      )
    }
    animations.current = started.filter((animation) => animation !== undefined)
    return Promise.all(animations.current.map((animation) => animation.finished)).then(
      () => true,
      () => false,
    )
  }

  useLayoutEffect(() => {
    const stage = parts.stage.current
    if (opened.current || !present || !stage) return
    opened.current = true
    const box = latest.current.photo
    const tile = tileOf(latest.current.tileId)
    const tileBox = tile && relativeTo(stage, tile.getBoundingClientRect())
    const transition = box ? transitionFor(tileBox, box, boundsOf(stage), reducedMotion()) : 'fade'
    if (transition === 'none') return
    const morph =
      transition === 'morph' && box && tile && tileBox ? { from: tileBox, to: box, photo: box, tile } : undefined
    void play(true, morph).then((done) => done && stop())
  })

  return async (from?: Rect) => {
    if (closing.current) return
    closing.current = true
    stop()
    const { tileId: id } = latest.current
    reveal({ id })
    if (reducedMotion()) {
      latest.current.onClose()
      return
    }
    let morph: { from: Rect; to: Rect; photo: Rect; tile: HTMLElement } | undefined
    for (let frame = 0; frame < REVEAL_FRAMES && !morph; frame += 1) {
      await nextFrame()
      const stage = parts.stage.current
      if (!stage) return
      const box = latest.current.photo
      const tile = tileOf(id)
      const tileBox = tile && relativeTo(stage, tile.getBoundingClientRect())
      if (box && tile && tileBox && transitionFor(tileBox, box, boundsOf(stage), false) === 'morph')
        morph = { from: from ?? box, to: tileBox, photo: box, tile }
    }
    if (!parts.stage.current) return
    if (await play(false, morph)) {
      showTile()
      latest.current.onClose()
    }
  }
}
