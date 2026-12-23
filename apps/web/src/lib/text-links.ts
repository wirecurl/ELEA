/** A link in a line of text: the words `[from, to)` it is made of and where it leads. */
export interface TextLink {
  from: number
  to: number
  href: string
}

const EMAIL = /[\p{L}\d._%+-]+@[\p{L}\d-]+(?:\.[\p{L}\d-]+)*\.\p{L}{2,}/gu
/** A page without `www.` counts by its ending; others are too often two words without the space between them. */
const ENDINGS = 'de|com|org|net|eu|at|ch|li|lu|fr|it|es|nl|be|dk|pl|cz|uk|info|io|app|dev|shop'
const PAGE = new RegExp(
  `(?<![\\p{L}\\d@._-])(?:https?://[^\\s]+|www\\.[^\\s]+\\.[^\\s]{2,}|(?:[\\p{L}\\d](?:[\\p{L}\\d-]*[\\p{L}\\d])?\\.)+(?:${ENDINGS})(?![\\p{L}\\d@-]|\\.\\p{L})(?:/[^\\s]*)?)`,
  'giu',
)
const IBAN = /(?<![\p{L}\d])[A-Z]{2}\d{2}(?: ?[A-Z\d]{4}){2,7}(?: ?[A-Z\d]{1,4})?(?![\p{L}\d])/gu
/** International, national as in most of Europe, and North American. */
const PHONE =
  /(?<![\p{L}\d.,:+/-])(?:\+\d|\(?0\d|\(\d{3}\) ?\d{3}-\d{4}(?!\d)|\d{3}-\d{3}-\d{4}(?!\d))(?:[\d()/ –-]*\d)?(?![\p{L}\d]|[.,:]\d)/gu
const PHONE_LABEL = /(?:tel|telefon|telephone|phone|fon|fax|mobil|mobile|handy|ruf|cell|call)\w*[.:]*\s*$/i
const DATE = /^\d{1,2}[/ –-]\d{1,2}[/ –-](?:\d{2}|\d{4})$/
/** What ends a sentence or a bracket around an address, not the address. */
const TRAILING = /[.,;:!?)\]}>'"’“”»«]+$/

function pageOf(found: string): string | undefined {
  const text = found.replace(TRAILING, '')
  const address = /^https?:\/\//i.test(text) ? text : `https://${text}`
  // The parser is the judge of what was read, as nothing but a page may be opened.
  return URL.canParse(address) ? new URL(address).href : undefined
}

/** What to dial for `found`, or `undefined` when it is some other number, such as that of a receipt. */
function numberOf(found: string, before: string): string | undefined {
  const digits = found.replace(/^(\+.*?)\(0\)/, '$1').replace(/[^\d+]/g, '')
  const count = digits.replace('+', '').length
  if (count < 6 || count > 15 || DATE.test(found)) return undefined
  // A bare row of digits is a number of anything, unless it says that it is dialled.
  const written = found.startsWith('+') || (/[()/ –-]/.test(found) && !found.startsWith('00'))
  return written || PHONE_LABEL.test(before) ? digits : undefined
}

/** The pages, e-mail addresses and phone numbers in the `words` of a line, in their order. */
export function linksIn(words: readonly string[]): TextLink[] {
  const starts: number[] = []
  let text = ''
  for (const word of words) {
    starts.push(text.length)
    text += `${word} `
  }
  const taken: { from: number; to: number }[] = []
  const links: TextLink[] = []
  const look = (pattern: RegExp, hrefOf: (found: string, before: string) => string | undefined) => {
    for (const { 0: found, index } of text.matchAll(pattern)) {
      const [start, end] = [index, index + found.trimEnd().length]
      const from = starts.findLastIndex((at) => at <= start)
      const to = starts.findLastIndex((at) => at < end) + 1
      if (taken.some((other) => from < other.to && other.from < to)) continue
      const href = hrefOf(found, text.slice(0, start))
      if (href === undefined) continue
      taken.push({ from, to })
      if (href !== '') links.push({ from, to, href })
    }
  }
  look(EMAIL, (found) => `mailto:${found}`)
  look(PAGE, pageOf)
  // Taken without a link, so no part of it is dialled.
  look(IBAN, () => '')
  look(PHONE, (found, before) => {
    const number = numberOf(found, before)
    return number && `tel:${number}`
  })
  return links.toSorted((one, other) => one.from - other.from)
}
