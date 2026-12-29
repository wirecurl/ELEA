import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { toast } from 'sonner'

import { m } from '@/paraglide/messages'
import { apiError, mockApi } from '@/test/api'

import { onceMade, saveOnceMade } from './made-download'

let saved: string[]

beforeEach(() => {
  saved = []
  vi.useFakeTimers()
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
    saved.push(this.getAttribute('href') ?? '')
  })
  vi.spyOn(toast, 'loading')
  vi.spyOn(toast, 'dismiss')
  vi.spyOn(toast, 'error')
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

const URL = '/api/assets/v/trimmed'
const made = () => new Response('x', { status: 206 })

describe('a download the server has to make first', () => {
  it('is saved at once when it is there, without a word', async () => {
    mockApi({ [`GET ${URL}`]: made })
    await saveOnceMade(URL)
    expect(saved).toEqual([URL])
    expect(toast.loading).not.toHaveBeenCalled()
  })

  it('is saved once it is made, and asked for only once at a time', async () => {
    const answers = [apiError(429, 'too_many_files'), apiError(404, 'not_ready')]
    const calls = mockApi({ [`GET ${URL}`]: () => answers.shift() ?? made() })
    const [first, second] = [saveOnceMade(URL), saveOnceMade(URL)]
    await vi.runAllTimersAsync()
    await Promise.all([first, second])
    expect(calls).toHaveLength(3)
    expect(saved).toEqual([URL])
    expect(toast.loading).toHaveBeenCalledTimes(1)
    expect(toast.dismiss).toHaveBeenCalledTimes(1)
  })

  it('says why there is none, and can be asked for again', async () => {
    mockApi({ [`GET ${URL}`]: () => apiError(404, 'rendition_unavailable') })
    await saveOnceMade(URL)
    await saveOnceMade(URL)
    expect(saved).toEqual([])
    expect(toast.error).toHaveBeenCalledTimes(2)
    expect(toast.error).toHaveBeenCalledWith(m.error_rendition_unavailable())
  })

  it('comes no more once the user cancels it', async () => {
    const ask = vi.fn(async () => undefined)
    const waiting = onceMade(ask)
    await vi.advanceTimersByTimeAsync(0)
    const cancel = vi.mocked(toast.loading).mock.calls[0]?.[1]?.cancel
    if (!cancel || typeof cancel !== 'object' || !('onClick' in cancel)) throw new Error('no way to cancel')
    // The message hands over the click, which nothing here reads.
    cancel.onClick(new MouseEvent('click') as never)
    await vi.runAllTimersAsync()
    expect(await waiting).toBeUndefined()
    expect(ask).toHaveBeenCalledTimes(1)
    expect(toast.dismiss).toHaveBeenCalledTimes(1)
  })
})
