import type { QueryClient, QueryKey } from '@tanstack/react-query'

import type { Asset, Command, TimelineAsset, TimelineView } from '@/lib/api/schema.gen'

/** Undoes an optimistic change. */
export type Rollback = () => void

/** What an optimistic change does to a timeline month of a view, and to the assets it names. */
interface Change {
  ids: ReadonlySet<string>
  /** Whether a view still shows an asset after the change. */
  keeps: (view: TimelineView) => boolean
  timeline: Partial<TimelineAsset>
  asset: Partial<Asset>
}

function changeOf(command: Command): Change | undefined {
  if (command.type === 'setFavourite') {
    const { favourite } = command
    return {
      ids: new Set(command.assetIds),
      keeps: (view) => favourite || view !== 'favourites',
      timeline: { favourite },
      asset: { favourite },
    }
  }
  if (command.type === 'setArchived') {
    const { archived } = command
    return {
      ids: new Set(command.assetIds),
      keeps: (view) => (view === 'archive') === archived,
      timeline: {},
      asset: { archived },
    }
  }
  return undefined
}

const isMonthKey = (
  key: QueryKey,
): key is ['timeline', TimelineView, string, number | null, string | null, 'month', string] =>
  key[0] === 'timeline' && key[5] === 'month'

/**
 * Shows a favourite or archive change at once, in the timeline views and the assets' details, before the server
 * answers. The outcome of other commands depends on the server, so they wait for it. Queries still loading are
 * cancelled, so an answer from before the change cannot overwrite it.
 */
export async function applyOptimistic(queryClient: QueryClient, command: Command): Promise<Rollback> {
  const change = changeOf(command)
  if (!change) return () => undefined
  const assetKeys = [...change.ids].map((id) => ['assets', id])
  await Promise.all([['timeline'], ...assetKeys].map((queryKey) => queryClient.cancelQueries({ queryKey })))

  const months = queryClient.getQueriesData<TimelineAsset[]>({
    queryKey: ['timeline'],
    predicate: (query) => isMonthKey(query.queryKey),
  })
  const assets = assetKeys.map((key) => [key, queryClient.getQueryData<Asset>(key)] as const)

  for (const [key, data] of months) {
    if (!data || !isMonthKey(key) || !data.some((asset) => change.ids.has(asset.id))) continue
    const keeps = change.keeps(key[1])
    queryClient.setQueryData<TimelineAsset[]>(
      key,
      data.flatMap((asset) => (change.ids.has(asset.id) ? (keeps ? [{ ...asset, ...change.timeline }] : []) : [asset])),
    )
  }
  for (const [key, data] of assets) {
    if (data) queryClient.setQueryData<Asset>(key, { ...data, ...change.asset })
  }

  return () => {
    for (const [key, data] of [...months, ...assets]) queryClient.setQueryData(key, data)
  }
}

/** The queries whose answers a command can change. */
function affected(command: Command): QueryKey[] {
  switch (command.type) {
    case 'setFavourite':
    case 'setArchived':
      return [['timeline'], ['albums'], ['people'], ...command.assetIds.map((id) => ['assets', id])]
    case 'setCaption':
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
    case 'setCaptureTime':
    case 'shiftCaptureTime':
    case 'setCaptureOffset':
    case 'resetCaptureTime':
    case 'setLocation':
    case 'removeLocation':
    case 'resetLocation':
      return [['timeline'], ['albums'], ['duplicates'], ...command.assetIds.map((id) => ['assets', id])]
    case 'setPhotoEdit':
      return [['timeline'], ['albums'], ['duplicates'], ['assets', command.assetId]]
    case 'adjustPhotos':
    case 'turnPhotos':
    case 'resetPhotoEdit':
      return [['timeline'], ['albums'], ['duplicates'], ...command.assetIds.map((id) => ['assets', id])]
    case 'undoPhotoEdit':
    case 'undoCorrection':
      return [['timeline'], ['albums'], ['duplicates'], ['assets']]
    case 'createAlbum':
    case 'createSmartAlbum':
    case 'setAlbumRule':
    case 'renameAlbum':
    case 'deleteAlbum':
    case 'addToAlbum':
    case 'removeFromAlbum':
    case 'undoAlbumChange':
      return [['albums']]
    case 'renamePerson':
    case 'setPersonHidden':
    case 'setPersonCover':
    case 'mergePeople':
    case 'createPerson':
    case 'assignFaces':
    case 'rejectFaces':
    case 'keepPeopleApart':
    case 'addFace':
    case 'moveFace':
    case 'dismissFace':
    case 'undoPeopleEdit':
      return [['people'], ['timeline'], ['assets'], ['albums']]
  }
}

/** Fetches again what a command changed, or would have changed when it failed. */
export async function invalidateAfter(queryClient: QueryClient, command: Command): Promise<void> {
  await Promise.all(affected(command).map((queryKey) => queryClient.invalidateQueries({ queryKey })))
}
