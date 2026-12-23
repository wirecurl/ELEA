/** Browsers leave HEIC, RAW and some video files out of `image/*` and `video/*` on some systems. */
const MEDIA_EXTENSIONS = [
  'heic',
  'heif',
  'avif',
  'dng',
  'cr2',
  'cr3',
  'nef',
  'arw',
  'raf',
  'orf',
  'rw2',
  'mov',
  'mp4',
  'm4v',
  '3gp',
  'mts',
  'm2ts',
]

/** Whether a drag carries files from outside the browser. */
export const carriesFiles = (transfer: DataTransfer | null) => transfer?.types.includes('Files') === true

/** What the file pickers offer. */
export const ACCEPTED_FILES = ['image/*', 'video/*', ...MEDIA_EXTENSIONS.map((extension) => `.${extension}`)].join(',')

const mediaExtensions = new Set(MEDIA_EXTENSIONS)

export function isMedia(file: File): boolean {
  if (file.type.startsWith('image/') || file.type.startsWith('video/')) return true
  const dot = file.name.lastIndexOf('.')
  return dot > 0 && mediaExtensions.has(file.name.slice(dot + 1).toLowerCase())
}

/** Files and folders whose name starts with a dot are the system's (`.DS_Store`, `._IMG_0001.JPG`, `.thumbnails`). */
export const isHidden = (path: string) => path.split('/').some((part) => part.startsWith('.'))

export interface FolderFiles {
  files: File[]
  /** Files left out because they are no photos or videos; hidden files are left out without being counted. */
  skipped: number
}

/** A file found in a folder, with its path from the folder that was picked or dropped. */
export interface FoundFile {
  file: File
  path: string
}

/** The photos and videos among files found in folders, in the order of their paths. */
export function mediaOf(found: readonly FoundFile[]): FolderFiles {
  const result: FolderFiles = { files: [], skipped: 0 }
  const sorted = [...found].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0))
  for (const { file, path } of sorted) {
    if (isHidden(path)) continue
    if (isMedia(file)) result.files.push(file)
    else result.skipped += 1
  }
  return result
}

/** The parts of the browser's `FileSystemEntry` that reading a dropped folder needs. */
export interface Entry {
  name: string
  fullPath: string
  isFile: boolean
  isDirectory: boolean
}

export interface FolderEntry extends Entry {
  createReader: () => {
    readEntries: (found: (entries: Entry[]) => void, failed: (error: unknown) => void) => void
  }
}

export interface FileEntry extends Entry {
  file: (found: (file: File) => void, failed: (error: unknown) => void) => void
}

export interface DroppedItem {
  kind: string
  getAsFile: () => File | null
  webkitGetAsEntry: () => Entry | null
}

/** What was dropped: files as they are, folders to be read. */
export interface Dropped {
  files: File[]
  folders: FolderEntry[]
}

const isFolder = (entry: Entry | null): entry is FolderEntry => entry?.isDirectory === true
const isFile = (entry: Entry): entry is FileEntry => entry.isFile

/** Takes the items of a drop; it must run in the drop's handler, since the browser empties them afterwards. */
export function dropped(items: ArrayLike<DroppedItem>): Dropped {
  const result: Dropped = { files: [], folders: [] }
  for (const item of Array.from(items)) {
    if (item.kind !== 'file') continue
    const entry = item.webkitGetAsEntry()
    if (isFolder(entry)) {
      result.folders.push(entry)
      continue
    }
    const file = item.getAsFile()
    if (file) result.files.push(file)
  }
  return result
}

/** Every entry of a folder; the browser hands them out in batches until one comes back empty. */
async function entriesOf(folder: FolderEntry): Promise<Entry[]> {
  const reader = folder.createReader()
  const entries: Entry[] = []
  for (;;) {
    const batch = await new Promise<Entry[]>((resolve, reject) => reader.readEntries(resolve, reject))
    if (batch.length === 0) return entries
    entries.push(...batch)
  }
}

/** The files in dropped folders and all their subfolders, but for hidden ones. */
export async function filesIn(folders: readonly FolderEntry[]): Promise<FoundFile[]> {
  const found: FoundFile[] = []
  const walk = async (folder: FolderEntry): Promise<void> => {
    const entries = (await entriesOf(folder)).filter((entry) => !entry.name.startsWith('.'))
    await Promise.all(
      entries.map(async (entry) => {
        if (isFolder(entry)) return walk(entry)
        if (!isFile(entry)) return
        const file = await new Promise<File>((resolve, reject) => entry.file(resolve, reject))
        found.push({ file, path: entry.fullPath.replace(/^\//, '') })
      }),
    )
  }
  await Promise.all(folders.map(walk))
  return found
}

/** The photos and videos in dropped folders and all their subfolders. */
export const readFolders = async (folders: readonly FolderEntry[]): Promise<FolderFiles> =>
  mediaOf(await filesIn(folders))
