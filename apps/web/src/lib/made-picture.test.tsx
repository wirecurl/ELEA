import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { renderHook } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { empty, mockApi } from '@/test/api'

import { useMadePicture } from './made-picture'

const look = (first: string) => {
  const queryClient = new QueryClient()
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  )
  return renderHook(useMadePicture, { initialProps: first, wrapper })
}

describe('a picture the server makes when asked for', () => {
  // A photo counts as stepped past by the time it shows, which a busy machine would stretch.
  beforeEach(() => void vi.useFakeTimers())
  afterEach(() => void vi.useRealTimers())

  it('is asked for once its photo is looked at', async () => {
    const calls = mockApi({ 'GET /a': () => empty() })
    look('/a')
    await vi.advanceTimersByTimeAsync(249)
    expect(calls).toEqual([])
    await vi.advanceTimersByTimeAsync(1)
    expect(calls.map(({ path }) => path)).toEqual(['/a'])
  })

  it('is not asked for of a photo that is stepped past', async () => {
    const calls = mockApi({ 'GET /b': () => empty() })
    const { rerender } = look('/a')
    await vi.advanceTimersByTimeAsync(200)
    rerender('/b')
    await vi.advanceTimersByTimeAsync(1000)
    expect(calls.map(({ path }) => path)).toEqual(['/b'])
  })
})
