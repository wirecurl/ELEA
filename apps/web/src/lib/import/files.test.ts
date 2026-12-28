import { describe, expect, it } from 'vitest'

import { importable, picked } from './files'

const at = (path: string, type = '') => ({
  file: new File(['x'], path.slice(path.lastIndexOf('/') + 1), { type }),
  path,
})

describe('importable', () => {
  it('takes photos, videos, archives and the files that describe them', () => {
    const found = [
      at('takeout-001.zip'),
      at('takeout-002.TGZ'),
      at('takeout-003.tar.gz'),
      at('Takeout/Google Fotos/Fotos von 2019/a.jpg', 'image/jpeg'),
      at('Takeout/Google Fotos/Fotos von 2019/a.jpg.supplemental-metadata.json'),
      at('Takeout/Google Fotos/Fotos von 2019/b.MP4'),
      at('disk/old.zip'),
      at('disk/IMG_1.CR2.xmp'),
      at('disk/IMG_2.XMP'),
    ]
    expect(importable(found)).toEqual({ files: found, skipped: 0 })
  })

  it('counts what it leaves behind, but not hidden files', () => {
    const photo = at('disk/a.jpg', 'image/jpeg')
    const found = [
      photo,
      at('disk/notes.txt', 'text/plain'),
      at('disk/deep/down/old.zip'),
      at('disk/.DS_Store'),
      at('disk/.thumbnails/a.jpg', 'image/jpeg'),
    ]
    expect(importable(found)).toEqual({ files: [photo], skipped: 2 })
  })
})

describe('picked', () => {
  it('names files by their path in the folder, or by their name', () => {
    const single = new File(['x'], 'takeout.zip')
    const inFolder = new File(['x'], 'a.jpg')
    Object.defineProperty(inFolder, 'webkitRelativePath', { value: 'trip/a.jpg' })
    expect(picked([single, inFolder]).map(({ path }) => path)).toEqual(['takeout.zip', 'trip/a.jpg'])
    expect(picked(null)).toEqual([])
  })
})
