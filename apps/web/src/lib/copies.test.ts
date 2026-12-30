import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { CopyProgress } from '@/lib/api/schema.gen'
import { apiError, json, mockApi } from '@/test/api'

import { awaitCopies, forgetChoice, loadChoice, saveChoice, textLength } from './copies'

const progress = (made: number, failed: string[] = []): CopyProgress => ({ total: 200, made, failed })
const HOUR = 60 * 60 * 1_000

beforeEach(() => vi.useFakeTimers())

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  localStorage.clear()
})

/** Answers with `answers` one after the other, the last one for good, and tells when it was asked. */
function asked(answers: (() => Response)[]) {
  const times: number[] = []
  const start = Date.now()
  mockApi({
    'GET /api/copies/c': () => {
      times.push(Date.now() - start)
      const answer = answers.length > 1 ? answers.shift() : answers[0]
      return answer?.() ?? json(500, {})
    },
  })
  return times
}

describe('waiting for copies', () => {
  it('asks less and less often, and always well before the server gives them up', async () => {
    let made = 0
    const times = asked([() => json(200, progress(Math.min(200, made++)))])
    const seen: number[] = []
    const waiting = awaitCopies('c', new AbortController().signal, (next) => seen.push(next.made))
    await vi.advanceTimersByTimeAsync(HOUR)

    expect(await waiting).toEqual(progress(200))
    expect(seen.at(-1)).toBe(199)
    const gaps = times.slice(1).map((time, index) => time - (times[index] ?? 0))
    expect(gaps[0]).toBe(500)
    expect(gaps.at(-1)).toBe(5_000)
    expect(gaps).toEqual(gaps.toSorted((a, b) => a - b))
  })

  it('counts those that failed as done', async () => {
    asked([() => json(200, progress(198, ['x', 'y']))])
    expect(await awaitCopies('c', new AbortController().signal, vi.fn())).toEqual(progress(198, ['x', 'y']))
  })

  it('asks at once when somebody looks at the page again', async () => {
    const times = asked([() => json(200, progress(1)), () => json(200, progress(200))])
    const waiting = awaitCopies('c', new AbortController().signal, vi.fn())
    await vi.advanceTimersByTimeAsync(100)
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden')
    document.dispatchEvent(new Event('visibilitychange'))
    await vi.advanceTimersByTimeAsync(100)
    expect(times).toHaveLength(1)

    visibility.mockReturnValue('visible')
    document.dispatchEvent(new Event('visibilitychange'))
    await waiting
    expect(times).toEqual([0, 200])
  })

  it('goes on after a connection that was gone for a while', async () => {
    const lost = () => json(502, {})
    asked([() => json(200, progress(1)), lost, lost, lost, () => json(200, progress(200))])
    const waiting = awaitCopies('c', new AbortController().signal, vi.fn())
    await vi.advanceTimersByTimeAsync(60_000)
    expect(await waiting).toEqual(progress(200))
  })

  it('ends when no answer came for so long that the server gave them up', async () => {
    const times = asked([() => json(502, {})])
    const waiting = expect(awaitCopies('c', new AbortController().signal, vi.fn())).rejects.toMatchObject({
      status: 502,
    })
    await vi.advanceTimersByTimeAsync(HOUR)
    await waiting
    expect(times.at(-1)).toBeGreaterThanOrEqual(120_000)
    expect(times.at(-1)).toBeLessThan(130_000)
  })

  it.each([
    [507, 'insufficient_storage'],
    [507, 'originals_unavailable'],
    [400, 'copy_too_large'],
    [404, 'copy_not_found'],
  ])('ends at once when the server says %i %s', async (status, code) => {
    const times = asked([() => apiError(status, code)])
    await expect(awaitCopies('c', new AbortController().signal, vi.fn())).rejects.toMatchObject({ code })
    expect(times).toHaveLength(1)
  })

  it('ends without a word when it is cancelled, also in the middle of a question', async () => {
    const times = asked([() => json(200, progress(1))])
    const waits = new AbortController()
    const waiting = awaitCopies('c', waits.signal, vi.fn())
    await vi.advanceTimersByTimeAsync(100)
    waits.abort()
    expect(await waiting).toBeUndefined()

    const asks = new AbortController()
    const asking = awaitCopies('c', asks.signal, vi.fn())
    asks.abort()
    expect(await asking).toBeUndefined()
    await vi.advanceTimersByTimeAsync(HOUR)
    expect(times).toHaveLength(2)
  })
})

describe('the last choice', () => {
  it('is kept until the user signs out, and knows nothing of places', () => {
    expect(loadChoice()).toEqual({ side: '2048', text: '' })
    // More than the type says, as from a caller that hands over all it has.
    const all = { side: 'full', text: '© Anna', keepPlace: true } as const
    saveChoice(all)
    expect(loadChoice()).toEqual({ side: 'full', text: '© Anna' })
    expect(JSON.stringify({ ...localStorage })).not.toContain('keepPlace')
    forgetChoice()
    expect(loadChoice()).toEqual({ side: '2048', text: '' })
  })

  it.each(['{', '7', 'null', '{"side":"9000","text":7}'])(
    'starts anew from what it does not understand: %s',
    (saved) => {
      localStorage.setItem('elea-copies', saved)
      expect(loadChoice()).toEqual({ side: '2048', text: '' })
    },
  )
})

it('counts the characters of a text as the server does', () => {
  expect(textLength('  © Anna ')).toBe(6)
  expect(textLength('𝒜𝒷')).toBe(2)
})
