/**
 * The page's scroll position for components that follow it, read once per frame from one passive listener. It also
 * tells fast scrolling apart, during which grids leave out work for what flies past.
 */

type Listener = () => void

const listeners = new Set<Listener>()
/** Pixels per second, at which a viewport passes in a third of a second. */
const FAST_VIEWPORTS_PER_SECOND = 3
/** Scrolling counts as stopped when no scroll event came for this long. */
const STOP_MS = 60
/** The page counts as moving until this long after its last scroll, as the desktop app's timeline does. */
const LINGER_MS = 250

let frame = 0
let stopTimer: ReturnType<typeof setTimeout> | undefined
let lingerTimer: ReturnType<typeof setTimeout> | undefined
let moving = false
let lastY = 0
let lastTime = 0
let fast = false
let direction: 1 | -1 = 1

function notify() {
  for (const listener of listeners) listener()
}

function tick(time: number) {
  frame = 0
  const y = window.scrollY
  const elapsed = time - lastTime
  if (elapsed > 0 && lastTime > 0) {
    const speed = (Math.abs(y - lastY) / elapsed) * 1000
    fast = speed > FAST_VIEWPORTS_PER_SECOND * window.innerHeight
  }
  if (y !== lastY) direction = y > lastY ? 1 : -1
  lastY = y
  lastTime = time
  notify()
}

function onScroll() {
  if (!frame) frame = requestAnimationFrame(tick)
  moving = true
  clearTimeout(lingerTimer)
  lingerTimer = setTimeout(() => {
    moving = false
    notify()
  }, LINGER_MS)
  clearTimeout(stopTimer)
  stopTimer = setTimeout(() => {
    lastTime = 0
    if (!fast) return
    fast = false
    notify()
  }, STOP_MS)
}

/** Calls `listener` at most once a frame while the page scrolls, and once each when fast scrolling and moving stop. */
export function subscribeScroll(listener: Listener): () => void {
  if (listeners.size === 0) {
    lastY = window.scrollY
    window.addEventListener('scroll', onScroll, { passive: true })
  }
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
    if (listeners.size > 0) return
    window.removeEventListener('scroll', onScroll)
    cancelAnimationFrame(frame)
    frame = 0
    clearTimeout(stopTimer)
    clearTimeout(lingerTimer)
    fast = false
    moving = false
    lastTime = 0
  }
}

/** Whether the page scrolls by faster than a viewport in a third of a second. */
export const scrollsFast = () => fast

/** Down (1) or up (-1), as the page last moved. */
export const scrollDirection = () => direction

/** Whether the page has scrolled within the last quarter of a second. */
export const scrollMoves = () => moving
