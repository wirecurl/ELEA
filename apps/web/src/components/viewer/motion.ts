/** A box on screen in CSS pixels. */
export interface Rect {
  x: number
  y: number
  width: number
  height: number
}

/** Growing out of a tile, like the desktop app, a little quicker. */
export const OPEN_MS = 380
/** Shrinking back into it. */
export const CLOSE_MS = 340
/** Fading in or out where there is no tile. */
export const FADE_MS = 200

export const easeOutQuint = (t: number) => 1 - (1 - t) ** 5
export const easeOutQuart = (t: number) => 1 - (1 - t) ** 4

/** How the viewer comes or goes: out of or into the asset's tile, fading, or at once. */
export type Transition = 'morph' | 'fade' | 'none'

const sized = (rect: Rect) => rect.width > 0 && rect.height > 0

/** Whether `rect` lies wholly within `bounds`. */
export const within = (rect: Rect, bounds: Rect) =>
  rect.x >= bounds.x &&
  rect.y >= bounds.y &&
  rect.x + rect.width <= bounds.x + bounds.width &&
  rect.y + rect.height <= bounds.y + bounds.height

/**
 * How to come or go: through the tile when there is one wholly on screen and the photo has a place, else by fading;
 * without motion for those who asked for less.
 */
export function transitionFor(tile: Rect | undefined, photo: Rect, screen: Rect, reducedMotion: boolean): Transition {
  if (reducedMotion) return 'none'
  return tile && sized(tile) && sized(photo) && within(tile, screen) ? 'morph' : 'fade'
}

/**
 * Keyframes that carry a photo laid out at `photo` from the box `from` to the box `to`. The frame moves and stretches
 * to the box; the photo in it scales back so it keeps its proportions and fills the box, cropped as a grid tile
 * crops it. The easing is sampled into the frames, since the two must stay in step; play them linearly.
 */
export function morphFrames(
  from: Rect,
  to: Rect,
  photo: Rect,
  ease: (t: number) => number,
  steps = 30,
): { frame: Keyframe[]; photo: Keyframe[] } {
  const frame: Keyframe[] = []
  const inner: Keyframe[] = []
  for (let step = 0; step <= steps; step += 1) {
    const t = ease(step / steps)
    const box = {
      x: from.x + (to.x - from.x) * t,
      y: from.y + (to.y - from.y) * t,
      width: from.width + (to.width - from.width) * t,
      height: from.height + (to.height - from.height) * t,
    }
    const scaleX = box.width / photo.width
    const scaleY = box.height / photo.height
    const cover = Math.max(scaleX, scaleY)
    frame.push({
      transform: `translate(${box.x - photo.x}px, ${box.y - photo.y}px) scale(${scaleX}, ${scaleY})`,
    })
    inner.push({ transform: `scale(${cover / scaleX}, ${cover / scaleY})` })
  }
  return { frame, photo: inner }
}
