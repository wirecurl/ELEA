import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, fireEvent, render, screen } from '@testing-library/react'
import { toast, Toaster } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { m } from '@/paraglide/messages'
import { apiError, applied, commandOf, mockApi } from '@/test/api'

import { useCorrection } from './use-correction'

// A command that gets no answer is sent again after some seconds.
beforeEach(() => void vi.useFakeTimers())

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function Correct() {
  const { correct } = useCorrection()
  const run = () =>
    correct(['a', 'b', 'c'], (assetIds) => ({ type: 'removeLocation', assetIds }), 'Corrected.', { size: 1 })
  return <button onClick={() => void run()}>Correct</button>
}

/**
 * Corrects three assets with a command each and undoes that; `refuse` answers the undo of an asset's, if it does. Returns
 * whose correction was to be undone, and whether it was said to be.
 */
async function undo(refuse: (asset: string) => Response | undefined) {
  const corrected = new Map<string, string>()
  const undone = new Set<string>()
  mockApi({
    'POST /api/commands': (call) => {
      const { id, command } = commandOf(call)
      if (command.type === 'removeLocation') corrected.set(id, command.assetIds.join())
      if (command.type !== 'undoCorrection') return applied(call)
      const asset = corrected.get(command.commandId) ?? 'none'
      undone.add(asset)
      return refuse(asset) ?? applied(call)
    },
  })
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Toaster />
      <Correct />
    </QueryClientProvider>,
  )
  const success = vi.spyOn(toast, 'success')
  const click = async (name: string, time: number) => {
    fireEvent.click(screen.getByRole('button', { name }))
    await act(() => vi.advanceTimersByTimeAsync(time))
  }
  await click('Correct', 1_000)
  await click(m.action_undo(), 20_000)
  return { asked: [...undone], said: success.mock.calls.some(([message]) => message === m.correction_undone()) }
}

describe('undoing a correction', () => {
  it('goes on after a command that has nothing left to undo', async () => {
    const result = await undo((asset) => (asset === 'a' ? apiError(404, 'correction_not_found') : undefined))
    expect(result).toEqual({ asked: ['a', 'b', 'c'], said: true })
  })

  it('does not say that anything was undone when nothing was', async () => {
    const result = await undo(() => apiError(404, 'correction_not_found'))
    expect(result).toEqual({ asked: ['a', 'b', 'c'], said: false })
  })

  it('stops when the server is away', async () => {
    const result = await undo(() => apiError(503, 'unavailable'))
    expect(result).toEqual({ asked: ['a'], said: false })
  })
})
