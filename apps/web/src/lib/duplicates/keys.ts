/** What a key does in the comparison of duplicates. */
export type Action =
  | { type: 'previousGroup' }
  | { type: 'nextGroup' }
  | { type: 'previousCompared' }
  | { type: 'nextCompared' }
  | { type: 'keep'; index: number }
  | { type: 'flip' }
  | { type: 'toggleMode' }
  | { type: 'zoomIn' }
  | { type: 'zoomOut' }
  | { type: 'zoomReset' }
  | { type: 'zoomToggle' }
  | { type: 'toggleFacts' }
  | { type: 'merge' }
  | { type: 'dismiss' }
  | { type: 'help' }

/** A key press as the comparison reads it. */
interface Press {
  key: string
  altKey: boolean
  ctrlKey: boolean
  metaKey: boolean
}

/**
 * The action of a key, or `undefined` for keys the comparison leaves alone. Keys combined with Ctrl, Alt or Cmd stay
 * with the browser, so its own zoom and shortcuts keep working.
 */
export function actionOf(press: Press): Action | undefined {
  if (press.altKey || press.ctrlKey || press.metaKey) return undefined
  if (/^[1-9]$/.test(press.key)) return { type: 'keep', index: Number(press.key) - 1 }
  switch (press.key) {
    case 'ArrowLeft':
      return { type: 'previousGroup' }
    case 'ArrowRight':
      return { type: 'nextGroup' }
    case 'ArrowUp':
      return { type: 'previousCompared' }
    case 'ArrowDown':
      return { type: 'nextCompared' }
    case ' ':
      return { type: 'flip' }
    case 'f':
    case 'F':
      return { type: 'toggleMode' }
    case '+':
    case '=':
      return { type: 'zoomIn' }
    case '-':
      return { type: 'zoomOut' }
    case '0':
      return { type: 'zoomReset' }
    case 'z':
    case 'Z':
      return { type: 'zoomToggle' }
    case 'i':
    case 'I':
      return { type: 'toggleFacts' }
    case 'm':
    case 'M':
      return { type: 'merge' }
    case 'd':
    case 'D':
      return { type: 'dismiss' }
    case '?':
      return { type: 'help' }
    default:
      return undefined
  }
}

/** The next asset to compare with `keep`, stepping by `step` through the others and around. */
export function stepCompared(ids: readonly string[], keep: string, compared: string, step: 1 | -1): string {
  const others = ids.filter((id) => id !== keep)
  if (others.length === 0) return compared
  const index = others.indexOf(compared)
  if (index < 0) return (step === 1 ? others[0] : others.at(-1)) ?? compared
  return others[(index + step + others.length) % others.length] ?? compared
}
