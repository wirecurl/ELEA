import { subjectUrl } from './api/endpoints'
import { isSubjectSize, type Subject } from './color/subject'

/** The maps that were loaded last, by their names, which tell what is in them. */
const kept = new Map<string, Promise<Subject>>()
/** How many of them: that of the photo in the editor and those of its other states. */
const MOST_KEPT = 4

/** Where the subject of a photo was found. Fails when its map cannot be loaded. */
export function loadSubject(assetId: string, map: string): Promise<Subject> {
  const loading = kept.get(map) ?? load(subjectUrl(assetId, map))
  kept.delete(map)
  kept.set(map, loading)
  for (const old of [...kept.keys()].slice(0, -MOST_KEPT)) kept.delete(old)
  loading.catch(() => kept.get(map) === loading && kept.delete(map))
  return loading
}

async function load(url: string): Promise<Subject> {
  const image = new Image()
  image.src = url
  await image.decode()
  const size = { width: image.naturalWidth, height: image.naturalHeight }
  if (!isSubjectSize(size)) throw new Error('no map of a subject has this size')
  const canvas = Object.assign(document.createElement('canvas'), size)
  const context = canvas.getContext('2d', { willReadFrequently: true })
  if (!context) throw new Error('no canvas for the map of the subject')
  context.drawImage(image, 0, 0)
  const { data } = context.getImageData(0, 0, size.width, size.height)
  const cells = new Uint8Array(size.width * size.height)
  for (let cell = 0; cell < cells.length; cell += 1) cells[cell] = data[4 * cell]
  return { ...size, cells }
}
