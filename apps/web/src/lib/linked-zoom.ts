import type { Placed } from './picture-cut'
import type { Point } from './projection'
import { clamp, FIT, fitted, MAX_SCALE, type View } from './zoom'

/**
 * How two pictures of a photo in panes of their own are zoomed together, which may be cut differently. At level 0 each
 * fits its pane whole; from level 1 on, where the one that fits larger is at twice that, both show the same part of
 * the photo at the same size, as far as a perspective of one leaves it the same everywhere. In between the other catches
 * up.
 */
export interface LinkedView {
  /** Doublings of the picture that fits larger. */
  level: number
  /** The point of the photo at the centre of the panes. */
  point: Point
}

export const WHOLE: LinkedView = { level: 0, point: { x: 0, y: 0 } }

/** How many doublings larger than `pane` the picture `other` shows the photo while both fit. */
export function lead(pane: Placed, other: Placed): number {
  const enlarged = ({ cut, frame }: Placed) => fitted(frame).width / cut.width
  const ratio = Math.log2(enlarged(other) / enlarged(pane))
  return Number.isFinite(ratio) ? ratio : 0
}

/** The view of `pane` beside `other`. */
export function viewOf({ level, point }: LinkedView, pane: Placed, other: Placed): View {
  if (level <= 0) return FIT
  const behind = Math.max(0, lead(pane, other))
  const scale = 2 ** (level + behind * Math.min(1, level))
  return clamp({ scale, ...pane.cut.toPicture(point) }, pane.frame)
}

/** Changes the view of `pane`, which `other` follows. */
export function changeView(linked: LinkedView, pane: Placed, other: Placed, change: (view: View) => View): LinkedView {
  const ahead = lead(pane, other)
  const behind = Math.max(0, ahead)
  const view = change(viewOf(linked, pane, other))
  const doublings = Math.log2(view.scale)
  const level = doublings >= 1 + behind ? doublings - behind : doublings / (1 + behind)
  // Neither picture is enlarged further than a single one, or they would show different parts.
  const most = Math.max(1, Math.log2(MAX_SCALE) - Math.abs(ahead))
  if (level > most && linked.level >= most) return linked
  return { level: Math.min(level, most), point: pane.cut.toPhoto(view) }
}
