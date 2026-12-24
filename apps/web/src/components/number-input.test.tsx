import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { overwriteGetLocale } from '@/paraglide/runtime'

import { NumberField } from './number-field'
import { AmountSlider } from './photo-edit/amount-slider'

afterEach(() => {
  overwriteGetLocale(() => 'en')
})

const settled = vi.fn()

function Exposure() {
  const [value, setValue] = useState(0)
  return (
    <>
      <AmountSlider
        label="Exposure"
        value={value}
        min={-5}
        max={5}
        step={0.05}
        disabled={false}
        onChange={setValue}
        onSettle={settled}
      />
      <output>{value}</output>
    </>
  )
}

function Days() {
  const [value, setValue] = useState<number | null>(30)
  return <NumberField label="Days" value={value} allowOutOfRange max={365} onValueChange={setValue} />
}

function show(locale: 'en' | 'de') {
  overwriteGetLocale(() => locale)
  render(<Exposure />)
  const field = screen.getByRole<HTMLInputElement>('textbox', { name: 'Exposure' })
  const value = () => Number(screen.getByRole('status').textContent)
  return { user: userEvent.setup(), field, value }
}

describe.each([
  ['en', '+0.3', '-1.25'],
  ['de', '+0,3', '-1,25'],
] as const)('a number field in %s', (locale, positive, negative) => {
  it.each(['0.3', '0,3'])('reads %s as it is typed and pasted', async (text) => {
    const { user, field, value } = show(locale)
    await user.clear(field)
    await user.type(field, text)
    expect(value()).toBe(0.3)
    await user.tab()
    expect(field.value).toBe(positive)

    await user.clear(field)
    await user.paste(` ${text.replace('0', '-1').replace('3', '25')}\n`)
    expect(value()).toBe(-1.25)
    await user.tab()
    expect(field.value).toBe(negative)
    expect(settled).toHaveBeenCalled()
  })

  it.each(['1.234', '1,234', '1.234,5', '1,234.5', '1 234', 'none'])('refuses %s when it is pasted', async (text) => {
    const { user, field, value } = show(locale)
    await user.clear(field)
    await user.type(field, '2')
    await user.tripleClick(field)
    await user.paste(text)
    expect(field.value).toBe('2')
    expect(value()).toBe(2)
  })

  it('takes one decimal sign only and what is typed in the middle where it is typed', async () => {
    const { user, field, value } = show(locale)
    await user.clear(field)
    await user.type(field, '1.5,')
    expect(value()).toBe(1.5)
    await user.clear(field)
    await user.type(field, '25')
    await user.type(field, '.', { initialSelectionStart: 1 })
    await user.keyboard('1')
    expect(value()).toBe(2.15)
  })

  it('never shows thousands apart, which it would not read again', async () => {
    overwriteGetLocale(() => locale)
    render(<Days />)
    const user = userEvent.setup()
    const field = screen.getByRole<HTMLInputElement>('textbox', { name: 'Days' })
    await user.clear(field)
    await user.type(field, '1000')
    await user.tab()
    expect(field.value).toBe('1000')
    await user.type(field, '5')
    expect(field.value).toBe('10005')
  })
})
