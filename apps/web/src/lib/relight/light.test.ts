import { QueryClient } from '@tanstack/react-query'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { apiError, json, mockApi } from '@/test/api'
import { detail, entry } from '@/test/timeline'

import { forgetLight, hasRaw, lightAtHand, sensorLightQuery } from './light'

const PATH = 'GET /api/assets/a/sensor-light'
const asset = detail(entry('a', '2024-06'))
const ready = () => json(200, { state: 'ready', process: 1, rendering: { curve: [1] } })

let decode: ReturnType<typeof vi.spyOn>
let client: QueryClient
beforeEach(() => {
  client = new QueryClient()
  decode = vi.spyOn(HTMLImageElement.prototype, 'decode').mockResolvedValue(undefined)
})
afterEach(() => {
  client.clear()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('the light behind a photo', () => {
  it('is only looked for where there is a RAW', () => {
    const [jpeg] = asset.resources
    const raw = { ...jpeg, id: 'raw', cameraRaw: true }
    expect(hasRaw(asset)).toBe(false)
    expect(hasRaw({ ...asset, resources: [jpeg, raw] })).toBe(true)
    expect(hasRaw({ ...asset, kind: 'video', resources: [jpeg, raw] })).toBe(false)
  })

  it('is asked for until the server has made it', async () => {
    let asked = 0
    mockApi({ [PATH]: () => (++asked < 3 ? apiError(404, 'not_ready') : ready()) })
    const found = await client.fetchQuery(sensorLightQuery(asset, 'a-r'))
    expect(asked).toBe(3)
    expect(found).toMatchObject({ rendering: { curve: [1] } })
    const picture = typeof found === 'object' ? found.picture.getAttribute('src') : undefined
    expect(picture).toBe('/api/assets/a/sensor-light/picture?v=a-r')
  })

  it.each([
    ['refused', { state: 'refused', reason: 'unlike' }],
    ['newer', { state: 'ready', process: 2, rendering: {} }],
  ])('may be %s', async (expected, answer) => {
    mockApi({ [PATH]: () => json(200, answer) })
    expect(await client.fetchQuery(sensorLightQuery(asset, 'a-r'))).toBe(expected)
    expect(decode).not.toHaveBeenCalled()
  })

  it('is given up where there is none', async () => {
    const calls = mockApi({ [PATH]: () => apiError(404, 'raw_not_found') })
    await expect(client.fetchQuery(sensorLightQuery(asset, 'a-r'))).rejects.toThrow()
    expect(calls).toHaveLength(1)
  })

  it('is at hand when the server has it now, and otherwise nobody waits', async () => {
    const calls = mockApi({ [PATH]: () => (calls.length === 1 ? apiError(404, 'not_ready') : ready()) })
    expect(await lightAtHand(client, asset, 'a-r')).toBeUndefined()
    expect(calls).toHaveLength(1)
    const found = await lightAtHand(client, asset, 'a-r')
    expect(found).toHaveProperty('picture')
    expect(await lightAtHand(client, asset, 'a-r')).toBe(found)
    expect(calls).toHaveLength(2)
    forgetLight(client, 'a')
    await lightAtHand(client, asset, 'a-r')
    expect(calls).toHaveLength(3)
  })

  it('is not at hand while an editor waits for it', async () => {
    mockApi({ [PATH]: () => apiError(404, 'not_ready') })
    const waiting = client.fetchQuery(sensorLightQuery(asset, 'a-r'))
    waiting.catch(() => undefined)
    expect(await lightAtHand(client, asset, 'a-r')).toBeUndefined()
    await client.cancelQueries()
  })
})
