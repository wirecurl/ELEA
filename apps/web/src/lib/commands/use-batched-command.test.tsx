import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { toast } from 'sonner'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandsIn, mockApi } from '@/test/api'
import { entry } from '@/test/timeline'

import { MAX_COMMAND_ASSETS } from './send'
import { useBatchedCommand } from './use-batched-command'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const key = ['timeline', 'library', 'all', null, null, null, 'month', '2024-06']
const ids = Array.from({ length: MAX_COMMAND_ASSETS + 1 }, (_, index) => `id-${index}`)

function setup() {
  const queryClient = new QueryClient()
  queryClient.setQueryData(
    key,
    ids.map((id) => entry(id, '2024-06')),
  )
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  )
  const { result } = renderHook(() => useBatchedCommand(), { wrapper })
  const send = () => result.current.send(ids, (assetIds) => ({ type: 'setFavourite', assetIds, favourite: true }))
  const favourites = () => queryClient.getQueryData<TimelineAsset[]>(key)?.filter(({ favourite }) => favourite).length
  return { queryClient, send, favourites }
}

describe('useBatchedCommand', () => {
  it('shows the change of every batch before the first is answered, and refetches once after the last', async () => {
    let answer: () => void = () => undefined
    const calls = mockApi({
      'POST /api/commands': (call) =>
        new Promise<Response>((resolve) => {
          answer = () => resolve(applied(call))
        }),
    })
    const { queryClient, send, favourites } = setup()
    const invalidated = vi.spyOn(queryClient, 'invalidateQueries')

    let sent: Promise<unknown> = Promise.resolve()
    act(() => void (sent = send()))
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(1))
    expect(favourites()).toBe(ids.length)

    act(() => answer())
    await waitFor(() => expect(commandsIn(calls)).toHaveLength(2))
    expect(invalidated).not.toHaveBeenCalled()
    await act(async () => {
      answer()
      await sent
    })
    expect(invalidated.mock.calls.filter(([filters]) => filters?.queryKey?.[0] === 'timeline')).toHaveLength(1)
    expect(favourites()).toBe(ids.length)
  })

  it('takes the change back when the server refuses every batch', async () => {
    mockApi({ 'POST /api/commands': () => apiError(409, 'asset_trashed') })
    const shown = vi.spyOn(toast, 'error')
    const { send, favourites } = setup()

    await act(async () => void (await send()))

    expect(favourites()).toBe(0)
    expect(shown).toHaveBeenCalledWith(m.error_asset_trashed())
  })
})
