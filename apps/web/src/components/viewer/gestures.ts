/** A pointer's position at a time, in pixels and milliseconds. */
export interface Sample {
  x: number
  y: number
  time: number
}

/** A touch that moved less than this is a tap, not a drag. */
export const TAP_SLOP = 10
/** A touch held longer than this is no tap. */
export const TAP_MS = 300

/** Whether a touch from `down` to `up` was a tap. */
export const isTap = (down: Sample, up: Sample) =>
  Math.hypot(up.x - down.x, up.y - down.y) < TAP_SLOP && up.time - down.time < TAP_MS
