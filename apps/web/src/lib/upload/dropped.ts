export interface DroppedItem {
  kind: string
  getAsFile: () => File | null
  webkitGetAsEntry: () => { isDirectory: boolean } | null
}

/** The files of a drop, and how many folders it held; folders are not read. */
export function droppedFiles(items: ArrayLike<DroppedItem>): { files: File[]; folders: number } {
  const files: File[] = []
  let folders = 0
  for (const item of Array.from(items)) {
    if (item.kind !== 'file') continue
    if (item.webkitGetAsEntry()?.isDirectory) {
      folders += 1
      continue
    }
    const file = item.getAsFile()
    if (file) files.push(file)
  }
  return { files, folders }
}
