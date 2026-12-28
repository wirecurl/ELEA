import { m } from '@/paraglide/messages'

/** A key press. */
export interface Key {
  key: string
  shiftKey: boolean
  altKey: boolean
  ctrlKey: boolean
  metaKey: boolean
}

/** The key that shows the shortcuts of a place. */
export const HELP_KEY = '?'

/** Whether the key that makes a letter a command is held, which is another one on a Mac. */
const isCommand = (event: Key) => event.ctrlKey || event.metaKey

/**
 * Whether a key press is `shortcut`, named as in `aria-keyshortcuts`, such as `Shift+R` or the alternatives
 * `C Control+C`: with these modifiers and no others, whatever caps lock makes of the letter.
 */
export const isShortcut = (event: Key, shortcut: string): boolean =>
  shortcut.split(' ').some((one) => isPressed(event, one))

function isPressed(event: Key, shortcut: string): boolean {
  const modifiers = shortcut.split('+')
  const key = modifiers.pop() ?? ''
  return (
    event.key.toLowerCase() === key.toLowerCase() &&
    // Some keyboards write digits with Shift.
    (/^\d$/.test(key) || event.shiftKey === modifiers.includes('Shift')) &&
    isCommand(event) === modifiers.includes('Control') &&
    !event.altKey
  )
}

/** Whether a key press is the browser's, to copy the text that is selected or to paste over it. */
export const isForText = (event: Key) => isCommand(event) && getSelection()?.isCollapsed === false

/** Whether a key press writes `character`; which modifiers that takes is up to the keyboard. */
export const writes = (event: Key, character: string) => event.key === character && !isCommand(event)

/** Whether a key press asks for the shortcuts. */
export const asksForShortcuts = (event: Key) => writes(event, HELP_KEY)

const NAMES: Partial<Record<string, () => string>> = {
  ArrowLeft: () => '←',
  ArrowRight: () => '→',
  ArrowUp: () => '↑',
  ArrowDown: () => '↓',
  '-': () => '−',
  Control: () => (/Mac|iPhone|iPad/.test(navigator.userAgent) ? '⌘' : m.key_control()),
  Shift: m.key_shift,
  Delete: m.key_delete,
  Enter: m.key_enter,
  Escape: m.key_escape,
  Space: m.key_space,
}

/** A shortcut named as in `aria-keyshortcuts` the way it is written on the user's keyboard, of alternatives the first. */
export function shortcutLabel(shortcut: string): string {
  const [first] = shortcut.split(' ')
  if (first === '+') return first
  return first
    .split('+')
    .map((key) => NAMES[key]?.() ?? key)
    .join('+')
}

/** Whether keys typed into `target` are its own, as those of a field, a dialog or a menu are. */
export const ownsKeys = (target: EventTarget | null) =>
  target instanceof Element &&
  target.closest('input, textarea, [contenteditable], [role="dialog"], [role="alertdialog"], [role="menu"]') !== null

/**
 * Whether somebody else has used a key press. A button that cannot be used right now but keeps the focus prevents every
 * key without using it.
 */
export const isTaken = (event: KeyboardEvent) =>
  event.defaultPrevented && !(event.target instanceof Element && event.target.matches('[aria-disabled="true"]'))
