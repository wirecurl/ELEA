import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { toast } from 'sonner'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { TimelineAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { apiError, applied, mockApi } from '@/test/api'
import { entry } from '@/test/timeline'

import { useCommand } from './use-command'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const key = ['timeline', 'library', 'all', null, null, null, null, null, 'month', '2024-06']

function setup() {
  const queryClient = new QueryClient()
  queryClient.setQueryData(key, [entry('a', '2024-06')])
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
  )
  return { queryClient, ...renderHook(() => useCommand(), { wrapper }) }
}

const favourite = (queryClient: QueryClient) => queryClient.getQueryData<TimelineAsset[]>(key)?.[0]?.favourite

describe('useCommand', () => {
  it('keeps the change the server applied', async () => {
    mockApi({ 'POST /api/commands': applied })
    const { queryClient, result } = setup()

    await act(() => result.current.mutateAsync({ type: 'setFavourite', assetIds: ['a'], favourite: true }))

    expect(favourite(queryClient)).toBe(true)
  })

  it('takes the change back and says why when the server refuses it', async () => {
    let answer: () => void = () => undefined
    mockApi({
      'POST /api/commands': () =>
        new Promise<Response>((resolve) => {
          answer = () => resolve(apiError(409, 'asset_trashed'))
        }),
    })
    const shown = vi.spyOn(toast, 'error')
    const { queryClient, result } = setup()

    act(() => result.current.mutate({ type: 'setFavourite', assetIds: ['a'], favourite: true }))
    await waitFor(() => expect(favourite(queryClient)).toBe(true))
    act(() => answer())

    await waitFor(() => expect(favourite(queryClient)).toBe(false))
    expect(shown).toHaveBeenCalledWith(m.error_asset_trashed())
  })
})
