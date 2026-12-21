import { describe, expect, it } from 'vitest'

import de from '../messages/de.json'
import en from '../messages/en.json'

type Message = string | { match: Record<string, string> }[]

/** All wordings of a message: the text itself, or each plural form. */
const forms = (message: Message | undefined) =>
  typeof message === 'string' ? [message] : (message ?? []).flatMap((v) => Object.values(v.match))

const placeholders = (message: Message | undefined) =>
  [...new Set(forms(message).flatMap((text) => [...text.matchAll(/\{(\w+)\}/g)].map((m) => m[1])))].sort()

describe('translations', () => {
  const base = en as Record<string, Message>
  const locales = { de: de as Record<string, Message> }

  for (const [locale, messages] of Object.entries(locales)) {
    it(`${locale} has exactly the English keys`, () => {
      expect(Object.keys(messages).sort()).toEqual(Object.keys(base).sort())
    })

    it(`${locale} keeps every placeholder and leaves nothing empty`, () => {
      for (const [key, text] of Object.entries(base)) {
        if (key === '$schema') continue
        const wordings = forms(messages[key])
        expect(wordings.length > 0 && wordings.every((w) => w.trim()), key).toBe(true)
        expect(placeholders(messages[key]), key).toEqual(placeholders(text))
      }
    })
  }
})
