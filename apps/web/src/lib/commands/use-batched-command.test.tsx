import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { toast } from 'sonner'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Command, TimelineAsset } from '@/lib/api/schema.gen'
import { m } from '@/paraglide/messages'
import { apiError, applied, commandOf, commandsIn, mockApi } from '@/test/api'
import { entry } from '@/test/timeline'

import { MAX_COMMAND_ASSETS } from './send'
import { useBatchedCommand } from './use-batched-command'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const key = ['timeline', 'library', 'all', null, null, null, null, null, 'month', '2024-06']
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
  const favourite = (assetIds: string[]): Command => ({ type: 'setFavourite', assetIds, favourite: true })
  const send = (make = favourite) => result.current.send(ids, make)
  const favourites = () => queryClient.getQueryData<TimelineAsset[]>(key)?.filter(({ favourite }) => favourite).length
  return { queryClient, send, favourites }
}

/** A server where some assets are deleted and some in the trash, which only trashing and deleting do not mind. */
function withGone(deleted: readonly string[], trashed: readonly string[] = []) {
  return mockApi({
    'POST /api/commands': (call) => {
      const { command } = commandOf(call)
      if (!('assetIds' in command)) throw new Error('about assets')
      const among = (some: readonly string[]) => command.assetIds.filter((id) => some.includes(id))
      if (among(deleted).length > 0) return apiError(404, 'assets_not_found', among(deleted))
      const minds = command.type !== 'trash' && command.type !== 'deletePermanently'
      if (minds && among(trashed).length > 0) return apiError(409, 'asset_trashed', among(trashed))
      return applied(call)
    },
  })
}

const toasts = () => ({ error: vi.spyOn(toast, 'error'), warning: vi.spyOn(toast, 'warning') })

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
  it('changes the others when some are gone or in the trash, and says once how many were left', async () => {
    withGone(['id-0', `id-${MAX_COMMAND_ASSETS}`], ['id-1'])
    const { error, warning } = toasts()
    const { send, favourites } = setup()

    let result: Awaited<ReturnType<typeof send>> | undefined
    await act(async () => void (result = await send()))

    expect(result).toMatchObject({ failed: [], leftOut: [], gone: ['id-0', 'id-1', `id-${MAX_COMMAND_ASSETS}`] })
    expect(result?.done).toEqual(ids.slice(2, MAX_COMMAND_ASSETS))
    expect(favourites()).toBeGreaterThan(0)
    expect(error).not.toHaveBeenCalled()
    expect(warning.mock.calls).toEqual([[m.batch_gone({ count: 3, shown: '3' })]])
  })

  it('says why nothing changed when all of them are gone, and takes the change back', async () => {
    withGone(ids)
    const { error, warning } = toasts()
    const { send, favourites } = setup()

    await act(async () => void (await send()))

    expect(favourites()).toBe(0)
    expect(error.mock.calls).toEqual([[m.error_assets_not_found()]])
    expect(warning).not.toHaveBeenCalled()
  })

  it.each(['trash', 'deletePermanently'] as const)('takes what is gone already for done with %s', async (type) => {
    const calls = withGone(['id-0'], ['id-1'])
    const { error, warning } = toasts()
    const { send } = setup()

    let result: Awaited<ReturnType<typeof send>> | undefined
    await act(async () => void (result = await send((assetIds) => ({ type, assetIds }))))

    expect(result?.done.toSorted()).toEqual(ids.toSorted())
    expect(result).toMatchObject({ failed: [], leftOut: [], gone: [] })
    expect(commandsIn(calls)[1]).toEqual({ type, assetIds: ids.slice(1, MAX_COMMAND_ASSETS) })
    expect(error).not.toHaveBeenCalled()
    expect(warning).not.toHaveBeenCalled()
  })

  it('does not delete a photo that was restored meanwhile, nor the others of its batch', async () => {
    const calls = mockApi({ 'POST /api/commands': () => apiError(409, 'asset_not_trashed', ['id-1']) })
    const { error } = toasts()
    const { send } = setup()

    let result: Awaited<ReturnType<typeof send>> | undefined
    await act(async () => void (result = await send((assetIds) => ({ type: 'deletePermanently', assetIds }))))

    expect(result).toMatchObject({ done: [], failed: ids })
    expect(commandsIn(calls)).toHaveLength(2)
    expect(error).toHaveBeenCalledWith(m.error_asset_not_trashed())
  })
})
