const SIGNS = /[.,，．]/g

/**
 * Typed or pasted text of a number with `sign` as its decimal sign, whether that was a point or a comma. Neither ever
 * groups thousands here, so a number with several of them, and one such as 1.234 that may be either, is `undefined`.
 */
export function withDecimalSign(text: string, sign: '.' | ','): string | undefined {
  const trimmed = text.trim()
  if (/\d\s+\d/.test(trimmed) || (trimmed.match(SIGNS)?.length ?? 0) > 1) return undefined
  const signed = trimmed.replace(SIGNS, sign)
  return /(?<!\d)[1-9]\d{0,2}[.,]\d{3}(?!\d)/.test(signed) ? undefined : signed
}
