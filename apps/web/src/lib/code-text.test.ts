import { describe, expect, it } from 'vitest'

import { addressIn, visiblePieces } from './code-text'

const parts = (text: string) => {
  const address = addressIn(text)
  if (!address) return undefined
  expect(address.before + address.host + address.after).toBe(address.href)
  return [address.before, address.host, address.after]
}

describe('addressIn', () => {
  it.each([
    ['https://example.org', ['https://', 'example.org', '/']],
    ['HTTP://Example.org:8080/Menu?t=4#a', ['http://', 'example.org:8080', '/Menu?t=4#a']],
    [' https://example.org/a \n', ['https://', 'example.org', '/a']],
    ['https://[::1]:3000/', ['https://', '[::1]:3000', '/']],
  ])('knows the page of %s', (text, expected) => expect(parts(text)).toEqual(expected))

  it.each([
    ['https://bank.example@evil.example/login', ['https://bank.example@', 'evil.example', '/login']],
    ['https://a:b@evil.example/x@bank.example', ['https://a:b@', 'evil.example', '/x@bank.example']],
    ['https://a%40bank.example:p@evil.example/', ['https://a%40bank.example:p@', 'evil.example', '/']],
    ['https://evil.example\\@bank.example/', ['https://', 'evil.example', '/@bank.example/']],
    ['https://evil.example/https://bank.example', ['https://', 'evil.example', '/https://bank.example']],
  ])('tells the host from what looks like one in %s', (text, expected) => expect(parts(text)).toEqual(expected))

  it('writes foreign letters so that they cannot pass for others', () => {
    // The first letter is a Cyrillic one.
    expect(addressIn('https://аpple.example/')).toMatchObject({ host: 'xn--pple-43d.example', foreign: true })
    expect(addressIn('https://apple.example/')?.foreign).toBe(false)
  })

  it.each([
    'javascript:alert(1)',
    'data:text/html,<p>',
    'file:///etc/passwd',
    'intent://example.org#Intent;end',
    'tel:+491234',
    'WIFI:T:WPA;S:home;P:secret;;',
    'example.org',
    'see https://example.org',
    'https://',
    'https:///',
    'https://exa mple.org',
    'https://example.org/a b',
    'https://example.org/‮gnp.exe',
    'https://exam​ple.org',
    'https://exam\nple.org',
    `https://example.org/${'a'.repeat(2048)}`,
    '',
  ])('does not lead to %j', (text) => expect(addressIn(text)).toBeUndefined())
})

describe('visiblePieces', () => {
  it('shows what would not show or turn the text around', () => {
    expect(visiblePieces('a‮b\u0000ㅤ')).toEqual([
      { text: 'a', hidden: false },
      { text: 'U+202E', hidden: true },
      { text: 'b', hidden: false },
      { text: 'U+0000', hidden: true },
      { text: 'U+3164', hidden: true },
    ])
  })

  it('keeps lines, tabs and letters of any language', () => {
    const text = 'Grüße\r\n\tשלום 你好 🎉'
    expect(visiblePieces(text)).toEqual([{ text: 'Grüße\n\tשלום 你好 🎉', hidden: false }])
    expect(visiblePieces('')).toEqual([])
  })
})
