/** Where a QR code leads, as the browser goes there and not as the code writes it. */
export interface CodeAddress {
  href: string
  /** The site it belongs to, with foreign letters in the form that cannot pass for others (`xn--…`). */
  host: string
  /** What stands before and after the host in `href`. */
  before: string
  after: string
  /** Whether the host has letters of other alphabets. */
  foreign: boolean
}

/** Longer ones are no address anybody can check by reading, and some browsers do not open them. */
const MAX_ADDRESS = 2048
/** Control and format characters, line separators and blanks that show as nothing, or turn the text around them. */
const INVISIBLE = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}ᅟᅠㅤﾠ⠀]/u

/** The page a code leads to; nothing for any other text, which is never opened. */
export function addressIn(text: string): CodeAddress | undefined {
  const written = text.trim()
  if (written.length > MAX_ADDRESS || !/^https?:\/\//i.test(written) || INVISIBLE.test(written)) return undefined
  if (/\s/.test(written) || !URL.canParse(written)) return undefined
  const { href, host, hostname, username, password, protocol } = new URL(written)
  const user = username === '' && password === '' ? '' : href.slice(protocol.length + 2, href.indexOf('@') + 1)
  const before = `${protocol}//${user}`
  return {
    href,
    host,
    before,
    after: href.slice(before.length + host.length),
    foreign: hostname.split('.').some((label) => label.startsWith('xn--')),
  }
}

/** The text in pieces; those that would not show stand as their number, such as `U+202E`. Lines stay as they are. */
export function visiblePieces(text: string): { text: string; hidden: boolean }[] {
  const pieces: { text: string; hidden: boolean }[] = []
  for (const character of text.replaceAll('\r\n', '\n')) {
    const hidden = character !== '\n' && character !== '\t' && INVISIBLE.test(character)
    const shown = hidden
      ? `U+${(character.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, '0')}`
      : character
    const last = pieces.at(-1)
    if (last && !hidden && !last.hidden) last.text += shown
    else pieces.push({ text: shown, hidden })
  }
  return pieces
}
