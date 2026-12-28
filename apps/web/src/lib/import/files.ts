import { type FoundFile, isHidden, isMedia } from '@/lib/upload/dropped'

/** The archives the server opens. */
const ARCHIVE = /\.(zip|tgz|tar\.gz)$/i
/** What the picker for archives offers; some browsers know only the last extension of `.tar.gz`. */
export const ACCEPTED_ARCHIVES = '.zip,.tgz,.gz'

export interface PickedFiles {
  files: FoundFile[]
  /** Files left out because an import has no use for them; hidden files are left out without being counted. */
  skipped: number
}

/** An archive picked by itself or lying directly in the picked folder; the server does not open others. */
const isArchive = (path: string) => ARCHIVE.test(path) && path.split('/').length <= 2

/** What is said about a photo in a file beside it, by Google or by a program for photos. */
const BESIDE = /\.(json|xmp)$/i

/** What of the picked files an import needs: photos, videos, archives, and the files that describe them. */
export function importable(found: readonly FoundFile[]): PickedFiles {
  const result: PickedFiles = { files: [], skipped: 0 }
  for (const { file, path } of found) {
    if (isHidden(path)) continue
    if (isArchive(path) || isMedia(file) || BESIDE.test(path)) result.files.push({ file, path })
    else result.skipped += 1
  }
  return result
}

/** Files from an input, by their path when a folder was picked, else by their name. */
export const picked = (files: Iterable<File> | null): FoundFile[] =>
  Array.from(files ?? [], (file) => ({ file, path: file.webkitRelativePath || file.name }))
