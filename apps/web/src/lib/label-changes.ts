import type { AssetLabels } from '@/lib/api/schema.gen'
import { keywordKey } from '@/lib/keywords'

/** What to change about the stars and keywords of assets. What it leaves out stays. */
export interface LabelChange {
  /** So many stars, `null` for none. */
  rating?: number | null
  add: readonly string[]
  remove: readonly string[]
}

export interface KeywordShare {
  name: string
  /** How many of the assets have it. */
  count: number
}

/** The keywords of assets with how many have each, in the order the server gives them. */
export function keywordShares(assets: readonly AssetLabels[]): KeywordShare[] {
  const shares = new Map<string, KeywordShare>()
  for (const name of assets.flatMap(({ keywords }) => keywords)) {
    const share = shares.get(keywordKey(name))
    if (share) share.count += 1
    else shares.set(keywordKey(name), { name, count: 1 })
  }
  return [...shares].sort(([one], [other]) => (one < other ? -1 : 1)).map(([, share]) => share)
}

/** How many of the assets have how many stars, the most stars first and `null` for none last. */
export function ratingShares(assets: readonly AssetLabels[]): { rating: number | null; count: number }[] {
  return [5, 4, 3, 2, 1, null]
    .map((rating) => ({ rating, count: assets.filter((asset) => asset.rating === rating).length }))
    .filter(({ count }) => count > 0)
}

/** The labels of an asset once `change` is made, as the server makes it. */
export function changed({ assetId, rating, keywords }: AssetLabels, { add, remove, ...change }: LabelChange) {
  const gone = new Set(remove.map(keywordKey))
  const kept = new Map(keywords.map((name) => [keywordKey(name), name] as const).filter(([key]) => !gone.has(key)))
  for (const name of add) if (!kept.has(keywordKey(name))) kept.set(keywordKey(name), name)
  return { assetId, rating: change.rating === undefined ? rating : change.rating, keywords: [...kept.values()] }
}

const lacking = (names: readonly string[], others: readonly string[]) => {
  const keys = new Set(others.map(keywordKey))
  return names.filter((name) => !keys.has(keywordKey(name)))
}

export const areSame = (one: AssetLabels, other: AssetLabels) =>
  one.rating === other.rating &&
  one.keywords.length === other.keywords.length &&
  lacking(one.keywords, other.keywords).length === 0

/** An asset whose labels a change turned from `before` into `after`. */
export interface ChangedLabels {
  before: AssetLabels
  after: AssetLabels
}

/** How to give assets back what a change took from them, as changes that are the same for many. */
export interface Restoring {
  changes: { ids: string[]; change: LabelChange }[]
  restored: ReadonlySet<string>
  /** Those that are not as the change left them any more. */
  kept: string[]
}

/** Takes back a change of the assets that are `now` as it left them. */
export function restoring(made: readonly ChangedLabels[], now: readonly AssetLabels[]): Restoring {
  const current = new Map(now.map((asset) => [asset.assetId, asset]))
  const groups = new Map<string, { ids: string[]; change: LabelChange }>()
  const restored = new Set<string>()
  const kept: string[] = []
  for (const { before, after } of made) {
    const id = before.assetId
    const asset = current.get(id)
    if (!asset || !areSame(asset, after)) {
      kept.push(id)
      continue
    }
    restored.add(id)
    const changes: LabelChange[] = [
      ...(before.rating === after.rating ? [] : [{ rating: before.rating, add: [], remove: [] }]),
      ...lacking(before.keywords, after.keywords).map((name) => ({ add: [name], remove: [] })),
      ...lacking(after.keywords, before.keywords).map((name) => ({ add: [], remove: [name] })),
    ]
    for (const change of changes) {
      const key = JSON.stringify(change)
      const group = groups.get(key) ?? { ids: [], change }
      group.ids.push(id)
      groups.set(key, group)
    }
  }
  return { changes: [...groups.values()], restored, kept }
}
