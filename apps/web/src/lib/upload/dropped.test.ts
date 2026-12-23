import { describe, expect, it } from 'vitest'

import { type Entry, type FileEntry, type FolderEntry, dropped, filesIn, mediaOf, readFolders } from './dropped'

const file = (name: string, type = '') => new File([new Uint8Array(4)], name, { type })

function fileEntry(path: string, content: File | Error): FileEntry {
  return {
    name: path.slice(path.lastIndexOf('/') + 1),
    fullPath: path,
    isFile: true,
    isDirectory: false,
    file: (found, failed) => (content instanceof Error ? failed(content) : found(content)),
  }
}

/** A folder that hands out its entries `batch` at a time, as browsers do. */
function folderEntry(path: string, entries: Entry[], batch = 2): FolderEntry {
  return {
    name: path.slice(path.lastIndexOf('/') + 1),
    fullPath: path,
    isFile: false,
    isDirectory: true,
    createReader: () => {
      let next = 0
      return {
        readEntries: (found) => {
          const part = entries.slice(next, next + batch)
          next += batch
          setTimeout(() => found(part), 0)
        },
      }
    },
  }
}

describe('dropped', () => {
  const item = (content: File | Entry | null, kind = 'file') => ({
    kind,
    getAsFile: () => (content instanceof File ? content : null),
    webkitGetAsEntry: () => (content instanceof File || content === null ? null : content),
  })

  it('keeps dropped files and folders apart and leaves out what is no file', () => {
    const a = file('a.jpg', 'image/jpeg')
    const trip = folderEntry('/trip', [])
    expect(dropped([item(a), item(trip), item(null, 'string'), item(null)])).toEqual({ files: [a], folders: [trip] })
  })
})

describe('mediaOf', () => {
  it('takes photos and videos by type or extension, in the order of their paths', () => {
    const [heic, mov, jpeg, raw] = [file('IMG_1.HEIC'), file('IMG_1.MOV'), file('b.jpg', 'image/jpeg'), file('c.dng')]
    expect(
      mediaOf([
        { file: jpeg, path: 'trip/b.jpg' },
        { file: mov, path: 'trip/a/IMG_1.MOV' },
        { file: raw, path: 'trip/c.dng' },
        { file: heic, path: 'trip/a/IMG_1.HEIC' },
      ]),
    ).toEqual({ files: [heic, mov, jpeg, raw], skipped: 0 })
  })

  it('counts other files and leaves out hidden ones without counting them', () => {
    const photo = file('a.jpg', 'image/jpeg')
    expect(
      mediaOf([
        { file: photo, path: 'trip/a.jpg' },
        { file: file('notes.txt', 'text/plain'), path: 'trip/notes.txt' },
        { file: file('README'), path: 'trip/README' },
        { file: file('.DS_Store'), path: 'trip/.DS_Store' },
        { file: file('._a.jpg', 'image/jpeg'), path: 'trip/._a.jpg' },
        { file: file('b.jpg', 'image/jpeg'), path: 'trip/.thumbnails/b.jpg' },
      ]),
    ).toEqual({ files: [photo], skipped: 2 })
  })
})

describe('filesIn', () => {
  it('names each file by its path from the dropped folder', async () => {
    const [a, json] = [file('a.jpg', 'image/jpeg'), file('a.jpg.json')]
    const trip = folderEntry('/trip', [
      folderEntry('/trip/day 1', [fileEntry('/trip/day 1/a.jpg', a), fileEntry('/trip/day 1/a.jpg.json', json)]),
      fileEntry('/trip/.DS_Store', file('.DS_Store')),
    ])
    expect(await filesIn([trip])).toEqual([
      { file: a, path: 'trip/day 1/a.jpg' },
      { file: json, path: 'trip/day 1/a.jpg.json' },
    ])
  })
})

describe('readFolders', () => {
  it('walks every subfolder, reading entries in batches until one is empty', async () => {
    const [a, b, c, d] = ['a.jpg', 'b.jpg', 'c.mov', 'd.jpg'].map((name) => file(name, 'image/jpeg'))
    const trip = folderEntry('/trip', [
      fileEntry('/trip/a.jpg', a),
      fileEntry('/trip/notes.txt', file('notes.txt', 'text/plain')),
      folderEntry('/trip/beach', [fileEntry('/trip/beach/b.jpg', b), fileEntry('/trip/beach/c.mov', c)], 1),
      folderEntry('/trip/.thumbnails', [fileEntry('/trip/.thumbnails/x.jpg', file('x.jpg', 'image/jpeg'))]),
      fileEntry('/trip/.DS_Store', file('.DS_Store')),
    ])
    const more = folderEntry('/more', [fileEntry('/more/d.jpg', d)])
    expect(await readFolders([trip, more])).toEqual({ files: [d, a, b, c], skipped: 1 })
  })

  it('finds nothing in an empty folder', async () => {
    expect(await readFolders([folderEntry('/empty', [])])).toEqual({ files: [], skipped: 0 })
  })

  it('fails when a file cannot be read', async () => {
    const error = new Error('not readable')
    await expect(readFolders([folderEntry('/trip', [fileEntry('/trip/a.jpg', error)])])).rejects.toBe(error)
  })
})
