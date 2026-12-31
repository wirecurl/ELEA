const isWrittenIn = ({ target }: FocusEvent) => target instanceof HTMLInputElement && target.type === 'text'

/**
 * Knows from now on which pointers and keys are down, and with `fields` also whether someone is in a text field. Returns
 * what runs something once none is.
 */
export function watchHands(signal: AbortSignal, { fields = false } = {}): (then: () => void) => void {
  const held = new Set<number | string>()
  let waiting: (() => void) | undefined
  const runIfLetGo = () => {
    if (held.size > 0) return
    waiting?.()
    waiting = undefined
  }
  const letGo = (key: number | string) => {
    held.delete(key)
    runIfLetGo()
  }
  const options = { capture: true, signal }
  window.addEventListener('pointerdown', ({ pointerId }) => held.add(pointerId), options)
  window.addEventListener('pointerup', ({ pointerId }) => letGo(pointerId), options)
  window.addEventListener('pointercancel', ({ pointerId }) => letGo(pointerId), options)
  window.addEventListener('keydown', ({ code }) => held.add(code), options)
  window.addEventListener('keyup', ({ code }) => letGo(code), options)
  if (fields) {
    window.addEventListener('focusin', (event) => isWrittenIn(event) && held.add('field'), { signal })
    // Not captured: what was written counts first.
    window.addEventListener('focusout', (event) => isWrittenIn(event) && letGo('field'), { signal })
  }
  const letAllGo = () => {
    held.clear()
    runIfLetGo()
  }
  // Another window gets the end of what is held then. While captured, the blur of every element would come here, too.
  window.addEventListener('blur', letAllGo, { signal })
  return (then) => {
    waiting = then
    runIfLetGo()
  }
}
