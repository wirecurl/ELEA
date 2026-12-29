import type { QueryClient, QueryFilters, QueryKey } from '@tanstack/react-query'

import { pinsQuery, type timelineKey } from '@/lib/api/endpoints'
import type { Asset, Command, TimelineAsset, TimelineView } from '@/lib/api/schema.gen'
import { isSameKeyword, sortedKeywords } from '@/lib/keywords'
import { isPinCommand, type PinCommand, pinsAfter } from '@/lib/pins'

/** Undoes an optimistic change. */
export type Rollback = () => void

/** What an optimistic change does to a timeline month of a view, and to the assets it names. */
interface Change {
  ids: ReadonlySet<string>
  /** Whether a view still shows an asset after the change. */
  keeps: (view: TimelineView) => boolean
  timeline: Partial<TimelineAsset>
  asset: (asset: Asset) => Partial<Asset>
}

function changeOf(command: Command): Change | undefined {
  if (command.type === 'setFavourite') {
    const { favourite } = command
    return {
      ids: new Set(command.assetIds),
      keeps: (view) => favourite || view !== 'favourites',
      timeline: { favourite },
      asset: () => ({ favourite }),
    }
  }
  if (command.type === 'setArchived') {
    const { archived } = command
    return {
      ids: new Set(command.assetIds),
      keeps: (view) => (view === 'archive') === archived,
      timeline: {},
      asset: () => ({ archived }),
    }
  }
  if (command.type === 'setRating') {
    const { rating } = command
    return { ids: new Set(command.assetIds), keeps: () => true, timeline: {}, asset: () => ({ rating }) }
  }
  if (command.type === 'changeKeywords') {
    const { add = [], remove = [] } = command
    const has = (names: readonly string[], name: string) => names.some((other) => isSameKeyword(other, name))
    return {
      ids: new Set(command.assetIds),
      keeps: () => true,
      timeline: {},
      asset: ({ keywords }) => {
        const left = keywords.filter((name) => !has(remove, name))
        return { keywords: sortedKeywords([...left, ...add.filter((name) => !has(left, name))]) }
      },
    }
  }
  return undefined
}

/** The queries of single assets, found in one pass over the cache however many assets there are. */
const queriesOf = (ids: ReadonlySet<unknown>): QueryFilters => ({
  queryKey: ['assets'],
  predicate: ({ queryKey }) => ids.has(queryKey[1]),
})

type MonthKey = [...ReturnType<typeof timelineKey>, 'month', string, number]

const isMonthKey = (key: QueryKey): key is MonthKey => key[0] === 'timeline' && key[8] === 'month'

async function applyToPins(queryClient: QueryClient, command: PinCommand): Promise<Rollback> {
  const { queryKey } = pinsQuery
  await queryClient.cancelQueries({ queryKey })
  const pins = queryClient.getQueryData(queryKey)
  if (!pins) return () => undefined
  queryClient.setQueryData(queryKey, pinsAfter(pins, command))
  return () => queryClient.setQueryData(queryKey, pins)
}

/**
 * Shows a change of favourites, the archive, stars or keywords at once, in the timeline views and the assets' details,
 * and one of the pins, before the server answers. The outcome of other commands depends on the server, so they wait for
 * it. Queries still loading are cancelled, so an answer from before the change cannot overwrite it.
 */
export async function applyOptimistic(queryClient: QueryClient, command: Command): Promise<Rollback> {
  if (isPinCommand(command)) return applyToPins(queryClient, command)
  const change = changeOf(command)
  if (!change) return () => undefined
  await Promise.all([{ queryKey: ['timeline'] }, queriesOf(change.ids)].map((of) => queryClient.cancelQueries(of)))

  const months = queryClient.getQueriesData<TimelineAsset[]>({
    queryKey: ['timeline'],
    predicate: (query) => isMonthKey(query.queryKey),
  })
  const assets = queryClient.getQueriesData<Asset>(queriesOf(change.ids)).filter(([key]) => key.length === 2)

  for (const [key, data] of months) {
    if (!data || !isMonthKey(key) || !data.some((asset) => change.ids.has(asset.id))) continue
    const keeps = change.keeps(key[1])
    queryClient.setQueryData<TimelineAsset[]>(
      key,
      data.flatMap((asset) => (change.ids.has(asset.id) ? (keeps ? [{ ...asset, ...change.timeline }] : []) : [asset])),
    )
  }
  for (const [key, data] of assets) {
    if (data) queryClient.setQueryData<Asset>(key, { ...data, ...change.asset(data) })
  }

  return () => {
    for (const [key, data] of [...months, ...assets]) queryClient.setQueryData(key, data)
  }
}

/** The lists that show photos with their shape and the version of their pictures. */
const PICTURES: QueryKey[] = [['timeline'], ['albums'], ['duplicates']]

const HIDING: QueryKey[] = [...PICTURES, ['people'], ['pins'], ['trash'], ['notices'], ['assets']]

/** The queries whose answers a command can change. */
function affected(command: Command): QueryKey[] {
  switch (command.type) {
    case 'setFavourite':
    case 'setArchived':
      return [['timeline'], ['albums'], ['people'], ...command.assetIds.map((id) => ['assets', id])]
    case 'setRating':
      return [['timeline', 'search'], ['albums'], ...command.assetIds.map((id) => ['assets', id])]
    case 'changeKeywords':
      return [
        ['timeline', 'keywords'],
        ['timeline', 'search'],
        ['albums'],
        ...command.assetIds.map((id) => ['assets', id]),
      ]
    case 'setCaption':
    case 'keepPhotoVersion':
    case 'renamePhotoVersion':
    case 'dropPhotoVersion':
      return [['assets', command.assetId]]
    case 'setDisplay':
      return command.assetIds.map((id) => ['assets', id])
    case 'setStackKey':
      return [['timeline'], ['assets', command.assetId]]
    case 'trash':
    case 'restore':
    case 'deletePermanently':
      return [
        ['timeline'],
        ['albums'],
        ['people'],
        ['trash'],
        ['notices'],
        ...command.assetIds.map((id) => ['assets', id]),
      ]
    case 'hide':
    case 'undoHide':
      return HIDING
    case 'mergeDuplicates':
      return [
        ['timeline'],
        ['albums'],
        ['people'],
        ['trash'],
        ['duplicates'],
        ['notices'],
        ...command.assetIds.map((id) => ['assets', id]),
      ]
    case 'setContent':
      return [['timeline'], ['albums'], ...command.assetIds.map((id) => ['assets', id])]
    case 'setCaptureTime':
    case 'shiftCaptureTime':
    case 'setCaptureOffset':
    case 'resetCaptureTime':
    case 'setLocation':
    case 'removeLocation':
    case 'resetLocation':
      return [...PICTURES, ...command.assetIds.map((id) => ['assets', id])]
    case 'setPhotoEdit':
    case 'setVideoTrim':
      return [...PICTURES, ['assets', command.assetId]]
    case 'adjustPhotos':
    case 'turnPhotos':
    case 'resetPhotoEdit':
    case 'resetVideoTrim':
      return [...PICTURES, ...command.assetIds.map((id) => ['assets', id])]
    case 'undoPhotoEdit':
    case 'undoVideoTrim':
    case 'undoCorrection':
      return [...PICTURES, ['assets']]
    case 'createAlbum':
    case 'createSmartAlbum':
    case 'setAlbumRule':
    case 'renameAlbum':
    case 'setAlbumCover':
    case 'addToAlbum':
    case 'removeFromAlbum':
    case 'undoAlbumChange':
      return [['albums']]
    case 'deleteAlbum':
      return [['albums'], ['pins']]
    case 'renameTrip':
    case 'setTripHidden':
      return [['timeline', 'trips']]
    case 'pin':
    case 'unpin':
    case 'movePin':
      return [['pins']]
    case 'renamePerson':
    case 'setPersonHidden':
    case 'setPersonCover':
    case 'createPerson':
    case 'assignFaces':
    case 'rejectFaces':
    case 'keepPeopleApart':
    case 'addFace':
    case 'moveFace':
    case 'dismissFace':
      return [['people'], ['timeline'], ['assets'], ['albums']]
    case 'mergePeople':
    case 'undoPeopleEdit':
      return [['people'], ['timeline'], ['assets'], ['albums'], ['pins']]
  }
}

/** Fetches again, once, what commands changed, or would have changed when they failed. */
export async function invalidateAfter(queryClient: QueryClient, ...commands: Command[]): Promise<void> {
  // What is hidden must not show for a moment on the pages opened next, as other changes may.
  const forget = () => {
    for (const queryKey of commands.some(({ type }) => type === 'hide') ? HIDING : []) {
      queryClient.removeQueries({ queryKey, type: 'inactive' })
    }
  }
  forget()
  const keys = [...new Map(commands.flatMap(affected).map((key) => [JSON.stringify(key), key])).values()]
  const isAsset = ([area, id]: QueryKey) => area === 'assets' && id !== undefined
  const ids = new Set(keys.filter(isAsset).map(([, id]) => id))
  await Promise.all([
    ...keys.filter((key) => !isAsset(key)).map((queryKey) => queryClient.invalidateQueries({ queryKey })),
    queryClient.invalidateQueries(queriesOf(ids)),
  ])
  // The viewer has left them meanwhile.
  forget()
}

/** Fetches the lists again that show photos whose pictures have changed. */
export async function refreshPictures(queryClient: QueryClient): Promise<void> {
  await Promise.all(PICTURES.map((queryKey) => queryClient.invalidateQueries({ queryKey })))
}
