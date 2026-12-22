/** The type under which a drag carries the ids of the assets it moves. */
export const ASSETS_TYPE = 'application/x-elea-assets'

/** Whether a drag carries assets; their ids can only be read on the drop. */
export const carriesAssets = (transfer: DataTransfer | null) => transfer?.types.includes(ASSETS_TYPE) === true

export function putAssets(transfer: DataTransfer, ids: readonly string[]) {
  transfer.setData(ASSETS_TYPE, JSON.stringify(ids))
}

/** The ids a drop carries; `undefined` when they are missing or malformed, as from another page. */
export function takeAssets(transfer: DataTransfer): string[] | undefined {
  let value: unknown
  try {
    value = JSON.parse(transfer.getData(ASSETS_TYPE))
  } catch {
    return undefined
  }
  if (!Array.isArray(value) || value.length === 0) return undefined
  const ids: string[] = []
  for (const id of value) {
    if (typeof id !== 'string' || id === '') return undefined
    ids.push(id)
  }
  return ids
}
