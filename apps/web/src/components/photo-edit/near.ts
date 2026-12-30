/** How close to a mark over the photo a pointer takes it, in pixels of the screen. */
const NEAR = 10
const NEAR_TOUCH = 20
/** How far a mouse goes before that is more than a click. */
export const MOUSE_SLOP = 3
/** How far from a tap a pupil is looked for at most, in parts of the longer side: on a small screen that is close. */
const FARTHEST = 0.03

export const nearOf = (pointerType: string): number => (pointerType === 'touch' ? NEAR_TOUCH : NEAR)

/** How far from where one points a pupil is looked for, with so many `pixels` of the screen for the longer side. */
export const reachOf = (pointerType: string, pixels: number): number => Math.min(nearOf(pointerType) / pixels, FARTHEST)
