interface Key {
  key: string
  shiftKey: boolean
  altKey: boolean
  ctrlKey: boolean
  metaKey: boolean
}

/** Whether a letter was typed without a modifier, whatever caps lock makes of it. */
export const isPlainKey = (event: Key, letter: string) =>
  !event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey && event.key.toUpperCase() === letter
