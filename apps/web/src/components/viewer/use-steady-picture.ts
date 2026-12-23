import { useEffect, useState } from 'react'

/** What the viewer shows of an asset. */
export interface ShownPicture {
  assetId: string
  thumbnail: string
  preview: string
  /** Its width over its height, once known. */
  aspect: number | undefined
}

/**
 * The picture to show of an asset whose picture may change, as with an edit: the one before stays, in its shape, until
 * the next has loaded and is decoded. `ready` says that it is so already.
 */
export function useSteadyPicture(next: ShownPicture, ready: boolean): ShownPicture {
  const [shown, setShown] = useState(next)
  const loads = shown.assetId === next.assetId && shown.preview !== next.preview && !ready
  if (!loads && (shown.preview !== next.preview || shown.aspect !== next.aspect)) setShown(next)

  const { assetId, thumbnail, preview, aspect } = next
  useEffect(() => {
    if (!loads) return
    let current = true
    const image = new Image()
    const done = () => {
      if (current) setShown({ assetId, thumbnail, preview, aspect })
    }
    image.src = preview
    void image.decode().then(done, done)
    return () => {
      current = false
    }
  }, [loads, assetId, thumbnail, preview, aspect])

  return loads ? shown : next
}
