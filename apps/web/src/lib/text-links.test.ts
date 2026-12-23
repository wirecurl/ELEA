import { describe, expect, it } from 'vitest'

import { linksIn } from './text-links'

const linked = (line: string) => {
  const words = line.split(' ')
  return linksIn(words).map(({ from, to, href }) => [words.slice(from, to).join(' '), href])
}

describe('linksIn', () => {
  it.each([
    ['Mehr unter www.example.de.', [['www.example.de.', 'https://www.example.de/']]],
    ['http://example.com/a?b=1', [['http://example.com/a?b=1', 'http://example.com/a?b=1']]],
    ['(baeckerei-meier.de/brot)', [['(baeckerei-meier.de/brot)', 'https://baeckerei-meier.de/brot']]],
    ['WWW.BÄCKER.DE', [['WWW.BÄCKER.DE', 'https://www.xn--bcker-gra.de/']]],
  ])('finds the page in “%s”', (line, found) => expect(linked(line)).toEqual(found))

  it.each([
    'Ende.Danach geht es weiter',
    'z.B. am 1.2.2024',
    'https://',
    'javascript:alert(1)',
    'file:///etc/passwd',
    'bericht.pdf',
  ])('finds no page in “%s”', (line) => expect(linked(line)).toEqual([]))

  it('takes an address for e-mail as one, not as a page', () => {
    expect(linked('E-Mail: info@example.de, sonst nichts')).toEqual([['info@example.de,', 'mailto:info@example.de']])
  })

  it.each([
    ['Tel. 0761 / 123 45 - 0', '0761 / 123 45 - 0', 'tel:0761123450'],
    ['+49 (0) 761 12345', '+49 (0) 761 12345', 'tel:+4976112345'],
    ['(0761) 12345', '(0761) 12345', 'tel:076112345'],
    ['Tel: 076112345', '076112345', 'tel:076112345'],
    ['Call (555) 123-4567 now', '(555) 123-4567', 'tel:5551234567'],
    ['555-123-4567', '555-123-4567', 'tel:5551234567'],
    ['Tel. 0043 1 234567', '0043 1 234567', 'tel:00431234567'],
  ])('dials the number in “%s”', (line, words, href) => expect(linked(line)).toEqual([[words, href]]))

  it.each([
    'Datum 01.02.2024 07:30',
    '01/02/2024',
    '08-12-24',
    '0,99 EUR',
    'Bon 00123456789',
    'Bon 0012 3456 789',
    'Artikel 0761123456',
    'IBAN DE02 1203 0000 0000 2020 51',
    'IBAN DE02120300000000202051',
    '+49',
    'USt-ID DE0123456789',
  ])('dials nothing in “%s”', (line) => expect(linked(line)).toEqual([]))

  it('finds several in the order of the line', () => {
    expect(linked('+49 761 12345 info@example.de example.de').map(([, href]) => href)).toEqual([
      'tel:+4976112345',
      'mailto:info@example.de',
      'https://example.de/',
    ])
  })

  it('has none in a line without words', () => expect(linksIn([])).toEqual([]))
})
