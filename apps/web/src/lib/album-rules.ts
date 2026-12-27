import type {
  AlbumRule,
  AssetKind,
  Collection,
  KeywordsMatch,
  PeopleMatch,
  RuleCamera,
  RuleGone,
  TimelineScope,
} from '@/lib/api/schema.gen'
import { isNarrowed, type SearchOf } from '@/lib/search'
import { m } from '@/paraglide/messages'

/** The version of a rule, the first that has its criteria: apps from before read those of theirs. */
function versionOf(rule: Omit<AlbumRule, 'version'>): number {
  if (rule.unrated || rule.keywordsMatch === 'all') return 4
  if (rule.rating != null || (rule.keywords ?? []).length > 0) return 3
  return rule.collection != null ? 2 : 1
}

const YEARS = { first: 1800, last: 9998 }
const MAX_COUNT = 1000
/** The most entries the server takes in a list. */
export const MAX_ENTRIES = 10

export type TimeMode = 'any' | 'year' | 'dates' | 'last'

/** When photos were taken as the form holds it: what was entered for one mode stays while another is chosen. */
export interface TimeDraft {
  mode: TimeMode
  year: number | null
  /** The first and the last day, `YYYY-MM-DD`. */
  from: string | undefined
  to: string | undefined
  count: number | null
  unit: 'days' | 'months'
}

/** The criteria of a smart album as the form holds them. */
export interface RuleDraft {
  scope: TimelineScope
  people: string[]
  peopleMatch: PeopleMatch
  withoutPeople: string[]
  time: TimeDraft
  places: number[]
  withoutPlaces: number[]
  kind: AssetKind | undefined
  favourites: boolean
  cameras: RuleCamera[]
  contributors: string[]
  albums: string[]
  collection: Collection | undefined
  /** At least so many stars. */
  rating: number | undefined
  /** No stars, which leaves `rating` out. */
  unrated: boolean
  keywords: string[]
  keywordsMatch: KeywordsMatch
}

const timeDraftOf = (time: AlbumRule['time'], today: Date): TimeDraft => {
  const draft: TimeDraft = {
    mode: time?.type ?? 'any',
    year: today.getFullYear(),
    from: undefined,
    to: undefined,
    count: 12,
    unit: 'months',
  }
  switch (time?.type) {
    case 'year':
      return { ...draft, year: time.year }
    case 'dates':
      return { ...draft, from: time.from ?? undefined, to: time.to ?? undefined }
    case 'last':
      return { ...draft, count: time.count, unit: time.unit }
    default:
      return draft
  }
}

/** A rule to edit, without what it names that is `gone`, or the empty form. */
export function draftOf(rule: AlbumRule | undefined, gone: RuleGone | undefined, today: Date): RuleDraft {
  const left = <T>(entries: readonly T[] | undefined, lost: readonly T[] | undefined) =>
    (entries ?? []).filter((entry) => !lost?.includes(entry))
  return {
    scope: rule?.scope ?? 'all',
    people: left(rule?.people, gone?.people),
    peopleMatch: rule?.peopleMatch ?? 'all',
    withoutPeople: left(rule?.withoutPeople, gone?.people),
    time: timeDraftOf(rule?.time, today),
    places: left(rule?.places, gone?.places),
    withoutPlaces: left(rule?.withoutPlaces, gone?.places),
    kind: rule?.kind ?? undefined,
    favourites: rule?.favourites ?? false,
    cameras: rule?.cameras ?? [],
    contributors: rule?.contributors ?? [],
    albums: left(rule?.albums, gone?.albums),
    collection: rule?.collection ?? undefined,
    rating: rule?.rating ?? undefined,
    unrated: rule?.unrated ?? false,
    keywords: rule?.keywords ?? [],
    keywordsMatch: rule?.keywordsMatch ?? 'any',
  }
}

const isYear = (year: number | null): year is number =>
  year !== null && Number.isInteger(year) && year >= YEARS.first && year <= YEARS.last
const isCount = (count: number | null): count is number =>
  count !== null && Number.isInteger(count) && count >= 1 && count <= MAX_COUNT

/** Says what is wrong with the time, if anything. */
export function timeError({ mode, year, from, to, count }: TimeDraft): string | undefined {
  switch (mode) {
    case 'any':
      return undefined
    case 'year':
      return isYear(year) ? undefined : m.smart_year_invalid({ first: YEARS.first, last: YEARS.last })
    case 'dates':
      if (from === undefined && to === undefined) return m.smart_dates_missing()
      return from !== undefined && to !== undefined && from > to ? m.smart_dates_order() : undefined
    case 'last':
      return isCount(count) ? undefined : m.smart_count_invalid({ max: MAX_COUNT })
  }
}

/** The time the form describes; `null` for any and nothing while it is wrong. */
function timeOf(time: TimeDraft): AlbumRule['time'] {
  if (timeError(time) !== undefined) return undefined
  const { mode, year, from, to, count, unit } = time
  if (mode === 'year' && year !== null) return { type: 'year', year }
  if (mode === 'dates') return { type: 'dates', from: from ?? null, to: to ?? null }
  if (mode === 'last' && count !== null) return { type: 'last', count, unit }
  return null
}

/** All and any of a single keyword are the same, and any is what more apps can read. */
const matchOf = (keywords: readonly string[], match: KeywordsMatch) => (keywords.length > 1 ? match : 'any')

/** The rule the form describes; nothing while the time is wrong or no criterion is chosen. */
export function ruleOf({ time: entered, ...draft }: RuleDraft): AlbumRule | undefined {
  const time = timeOf(entered)
  if (time === undefined) return undefined
  const lists = [
    draft.people,
    draft.withoutPeople,
    draft.places,
    draft.withoutPlaces,
    draft.cameras,
    draft.contributors,
    draft.albums,
    draft.keywords,
  ]
  const chosen =
    draft.scope !== 'all' ||
    time !== null ||
    draft.kind !== undefined ||
    draft.favourites ||
    draft.collection !== undefined ||
    draft.rating !== undefined ||
    draft.unrated ||
    lists.some((list) => list.length > 0)
  if (!chosen) return undefined
  const rule = { ...draft, keywordsMatch: matchOf(draft.keywords, draft.keywordsMatch), time }
  return { version: versionOf(rule), ...rule }
}

/**
 * The filters of a search as a rule. Its words are not among them, as they put photos in an order and leave none out,
 * and neither is the archive, which no album shows. Nothing when no filter is left.
 */
export function ruleOfSearch(search: SearchOf): AlbumRule | undefined {
  if (search.archived || !isNarrowed(search)) return undefined
  const { kind, favourites = false, place, collection, people = [], rating, unrated, keywords = [], from, to } = search
  const dated = from !== undefined || to !== undefined
  const rule: Omit<AlbumRule, 'version'> = {
    scope: search.scope ?? 'all',
    kind,
    favourites,
    places: place === undefined ? [] : [place],
    collection,
    people,
    rating,
    unrated,
    keywords,
    keywordsMatch: matchOf(keywords, search.keywordsMatch ?? 'all'),
    time: dated ? { type: 'dates', from, to } : null,
  }
  return { version: versionOf(rule), ...rule }
}

/** Whether a rule leaves something out, which is only as good as what is known of the photos: it is not shared. */
export const leavesOut = ({ withoutPeople = [], withoutPlaces = [] }: AlbumRule) =>
  withoutPeople.length > 0 || withoutPlaces.length > 0
