/** Tells whether a value from outside is what it has to be. */
export type Check = (value: unknown) => boolean

export const between =
  (least: number, most: number): Check =>
  (value) =>
    typeof value === 'number' && value >= least && value <= most

export const text: Check = (value) => typeof value === 'string'

/** An object with none but these fields, each of them as it has to be or, unless it is needed, missing. */
export const fields =
  (checks: Readonly<Record<string, Check>>, needed: readonly string[] = []): Check =>
  (value) =>
    typeof value === 'object' &&
    value !== null &&
    !Array.isArray(value) &&
    needed.every((name) => Object.hasOwn(value, name)) &&
    Object.entries(value).every(([name, field]) => Object.hasOwn(checks, name) && checks[name](field))

export const all = (names: readonly string[], check: Check) => Object.fromEntries(names.map((name) => [name, check]))
