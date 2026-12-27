import type { ChipOption } from '@/components/chips-field'
import type { KeywordSummary } from '@/lib/api/schema.gen'

/** The longest keyword and the most a photo is given at once, as the server takes them. */
const MAX_LENGTH = 100
export const MAX_KEYWORDS = 100

/** What a keyword is compared by: neither its case nor how Unicode composes its letters tells two apart. */
export const keywordKey = (name: string) => name.normalize('NFC').toLowerCase().normalize('NFC')

/** Two keywords that are the same to the server. */
export const isSameKeyword = (one: string, other: string) => keywordKey(one) === keywordKey(other)

/** Keywords in the order the server gives them. */
export const sortedKeywords = (names: readonly string[]) =>
  names
    .map((name) => ({ name, key: keywordKey(name) }))
    .sort((one, other) => (one.key < other.key ? -1 : one.key > other.key ? 1 : 0))
    .map(({ name }) => name)

/** A keyword as it would be kept; nothing when what was typed cannot be one. */
export function keywordOf(typed: string): string | undefined {
  const name = typed.trim().replace(/\s+/g, ' ').normalize('NFC')
  return name === '' || [...name].length > MAX_LENGTH || /\p{Cc}/u.test(name) ? undefined : name
}

/** The keywords to choose from, the usual ones first. Those `chosen` are among them, spelled as they were chosen. */
export function keywordOptions(used: readonly KeywordSummary[], chosen: readonly string[]): ChipOption<string>[] {
  const spelled = new Map(chosen.map((name) => [keywordKey(name), name]))
  const names = [...used.map(({ name }) => spelled.get(keywordKey(name)) ?? name), ...chosen]
  return [...new Set(names)].map((name) => ({ value: name, label: name }))
}
