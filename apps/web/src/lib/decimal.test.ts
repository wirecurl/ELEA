import { expect, it } from 'vitest'

import { withDecimalSign } from './decimal'

it.each([
  ['0.3', '0,3'],
  ['0,3', '0,3'],
  ['-1.25', '-1,25'],
  ['−0.5°', '−0,5°'],
  [' +0.3\n', '+0,3'],
  ['3.', '3,'],
  ['.5', ',5'],
  ['0.125', '0,125'],
  ['12.3456', '12,3456'],
  ['0，3', '0,3'],
  ['100', '100'],
  ['1234', '1234'],
  ['-', '-'],
  ['', ''],
])('reads %j with either sign', (text, german) => {
  expect(withDecimalSign(text, ',')).toBe(german)
  expect(withDecimalSign(text, '.')).toBe(german.replace(',', '.'))
})

it.each(['1.234', '1,234', '-12.500', '100,000°', '1.234,5', '1,234.5', '0.3.1', '1.234.567', '1 234', '1 234,5'])(
  'does not guess what %j means',
  (text) => {
    expect(withDecimalSign(text, ',')).toBeUndefined()
    expect(withDecimalSign(text, '.')).toBeUndefined()
  },
)
