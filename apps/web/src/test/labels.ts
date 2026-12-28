import type { AssetLabels } from '@/lib/api/schema.gen'

import { apiError, applied, commandsIn, json, mockApi } from './api'
import { me, shellApi } from './app'
import { bucket, detail, entry, personal } from './timeline'

export const IDS = ['a', 'b', 'c']
const june = IDS.map((id, index) => entry(id, '2024-06', 20 - index))

/** A server that keeps the labels of three photos; `labels` may be changed as by somebody else. */
export function labelsApi(labels: Map<string, AssetLabels>, overrides: Parameters<typeof mockApi>[0] = {}) {
  return mockApi({
    ...shellApi(),
    'GET /api/me': () => json(200, me),
    'GET /api/libraries': () => json(200, [personal]),
    'GET /api/timeline/buckets?scope=all': () => json(200, [bucket('2024-06', 3)]),
    'GET /api/timeline?scope=all&month=2024-06&offset=0&limit=2000': () => json(200, june),
    ...Object.fromEntries(june.map((asset) => [`GET /api/assets/${asset.id}`, () => json(200, detail(asset))])),
    'GET /api/keywords?scope=all': () => json(200, [{ name: 'Strand', assetCount: 9 }]),
    'POST /api/assets/labels': (call) => {
      const { assetIds } = call.body as { assetIds: string[] }
      const gone = assetIds.filter((id) => !labels.has(id))
      return gone.length > 0
        ? apiError(404, 'assets_not_found', gone)
        : json(
            200,
            assetIds.map((id) => labels.get(id)),
          )
    },
    'POST /api/commands': (call) => {
      const [command] = commandsIn([call])
      if (command?.type === 'setRating') {
        for (const id of command.assetIds) setLabels(labels, id, { rating: command.rating ?? null })
      }
      if (command?.type === 'changeKeywords') {
        const { add = [], remove = [] } = command
        for (const id of command.assetIds) {
          const kept = (labels.get(id)?.keywords ?? []).filter((name) => !remove.includes(name))
          setLabels(labels, id, { keywords: [...new Set([...kept, ...add])] })
        }
      }
      return applied(call)
    },
    ...overrides,
  })
}

export function setLabels(labels: Map<string, AssetLabels>, id: string, change: Partial<AssetLabels>) {
  const asset = labels.get(id)
  if (asset) labels.set(id, { ...asset, ...change })
}

export const threePhotos = () =>
  new Map<string, AssetLabels>([
    ['a', { assetId: 'a', rating: 3, keywords: ['Boot', 'Zoo'] }],
    ['b', { assetId: 'b', rating: null, keywords: ['Zoo'] }],
    ['c', { assetId: 'c', rating: 3, keywords: ['Zoo'] }],
  ])
