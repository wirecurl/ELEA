/** Up to two letters for an avatar: the first of the first and last word of the name. */
export function initials(name: string): string {
  const words = name
    .trim()
    .split(/\s+/u)
    .filter((word) => word !== '')
  const first = words.at(0)
  const last = words.length > 1 ? words.at(-1) : undefined
  return [first, last]
    .map((word) => (word === undefined ? '' : ([...word].at(0) ?? '')))
    .join('')
    .toLocaleUpperCase()
}
