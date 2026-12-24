import { QueryClient } from '@tanstack/react-query'
import { afterEach, expect, it, vi } from 'vitest'

import { json, mockApi } from '@/test/api'
import { entry } from '@/test/timeline'

import { withStacks } from './stacks'

afterEach(() => vi.unstubAllGlobals())

it('asks for the stacks of a whole library a few at a time and keeps the order', async () => {
  let [open, most] = [0, 0]
  const stacked = Array.from({ length: 50 }, (_, index) => ({
    ...entry(`key${index}`, '2024-06', 1, { stack: { id: `s${index}`, size: 2 } }),
    archived: false,
  }))
  mockApi(
    Object.fromEntries(
      stacked.map((asset, index) => [
        `GET /api/timeline/stacks/s${index}?scope=all`,
        async () => {
          open += 1
          most = Math.max(most, open)
          await new Promise((resolve) => setTimeout(resolve, index % 3))
          open -= 1
          return json(200, { keyId: asset.id, assets: [asset, entry(`more${index}`, '2024-06')] })
        },
      ]),
    ),
  )
  const alone = { ...entry('alone', '2024-06'), archived: false }

  const all = await withStacks(new QueryClient(), { view: 'library', scope: 'all' }, [alone, ...stacked])

  expect(most).toBeLessThanOrEqual(6)
  expect(all.map(({ id }) => id)).toEqual(['alone', ...stacked.flatMap(({ id }, index) => [id, `more${index}`])])
})
