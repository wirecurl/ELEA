import { afterEach, describe, expect, it } from 'vitest'

import { baseLocale, setLocale } from '@/paraglide/runtime'

import { reportCsv } from './report'

afterEach(() => void setLocale(baseLocale, { reload: false }))

const remark = (path: string, file = 'takeout-001.zip') =>
  ({ path, file, outcome: 'skipped', reason: 'notMedia' }) as const

describe('reportCsv', () => {
  it('says in the language of the interface what became of each file', () => {
    void setLocale('en', { reload: false })
    expect(reportCsv([remark('a.txt')])).toBe(
      '﻿"File","Archive","Result","Reason"\r\n' +
        '"a.txt","takeout-001.zip","Left out","It is neither a photo nor a video."\r\n',
    )
    void setLocale('de', { reload: false })
    expect(reportCsv([remark('a.txt')])).toBe(
      '﻿"Datei";"Archiv";"Ergebnis";"Grund"\r\n' +
        '"a.txt";"takeout-001.zip";"Ausgelassen";"Es ist weder ein Foto noch ein Video."\r\n',
    )
  })

  it('lets no name break out of its field or become a formula', () => {
    const [, ...rows] = reportCsv([
      remark('a "b", c\nd.txt'),
      ...['=1+1', '+1', '-1', '@SUM(A1)', '\t=1'].map((name) => remark(name)),
    ]).split('\r\n')
    expect(rows[0]).toContain('"a ""b"", c\nd.txt"')
    expect(rows.slice(1, 6).map((row) => row.slice(0, 3))).toEqual(['"\'=', '"\'+', '"\'-', '"\'@', '"\'\t'])
  })
})
