import { useEffect, useState, useSyncExternalStore } from 'react'

import { useThumbnailUrl } from '@/components/media-urls'
import { scrollsFast, subscribeScroll } from '@/lib/window-scroll'

/**
 * The addresses of thumbnails seen in this page's life; they come from the browser's cache, so they show even while
 * flying past.
 */
const shown = new Set<string>()
/** A thumbnail that is still being made is asked for again after these delays. */
const RETRY_DELAYS_MS = [2_000, 6_000, 18_000]

/** A tile that leaves before its thumbnail arrived drops the request, so what is on screen next comes first. */
function dropWhenRemoved(image: HTMLImageElement | null) {
  if (!image) return
  return () => {
    if (image.complete) return
    // Only then is it gone; in development React also takes the ref from images that stay.
    queueMicrotask(() => {
      if (!image.isConnected) image.removeAttribute('src')
    })
  }
}

const PICTURE = 'absolute inset-0 size-full object-cover'

const unsubscribed = () => () => undefined
const settled = () => false

/**
 * An asset's thumbnail; `version` is its thumbhash. It is asked for once the page no longer scrolls past fast; `lazy`
 * also waits until it comes near. The picture before stays until a new one, such as that of an edit, can take its
 * place.
 */
export function Thumbnail({
  id,
  version,
  lazy = false,
}: {
  id: string
  version: string | null | undefined
  lazy?: boolean
}) {
  const url = useThumbnailUrl(id, version)
  const [asked, setAsked] = useState<{ id: string; url: string; before?: string }>({ id, url })
  const [requested, setRequested] = useState(() => shown.has(url) || !scrollsFast())
  // Only a tile that waits follows the scrolling; a dense grid holds a thousand that do not.
  const fast = useSyncExternalStore(requested ? unsubscribed : subscribeScroll, requested ? settled : scrollsFast)
  const [attempt, setAttempt] = useState(0)
  const [failed, setFailed] = useState(false)
  if (!requested && !fast) setRequested(true)
  if (asked.url !== url) {
    setAsked({ id, url, before: asked.id === id ? (asked.before ?? asked.url) : undefined })
    setAttempt(0)
    setFailed(false)
  }

  useEffect(() => {
    if (!failed) return
    const delay = RETRY_DELAYS_MS[attempt]
    if (delay === undefined) return
    const timer = setTimeout(() => {
      setFailed(false)
      setAttempt(attempt + 1)
    }, delay)
    return () => clearTimeout(timer)
  }, [failed, attempt])

  if (!requested) return null
  const { before } = asked
  return (
    <>
      {before !== undefined && <img key={before} src={before} alt="" draggable={false} className={PICTURE} />}
      {!failed && (
        <img
          key={attempt === 0 ? url : attempt}
          ref={dropWhenRemoved}
          // Before `src`, which the browser asks for as soon as it is set.
          loading={lazy ? 'lazy' : undefined}
          src={attempt === 0 ? url : `${url}${version ? '&' : '?'}attempt=${attempt}`}
          alt=""
          decoding="async"
          draggable={false}
          onLoad={({ currentTarget }) => {
            shown.add(url)
            if (before === undefined) return
            const done = () => setAsked((current) => (current.url === url ? { id, url } : current))
            void currentTarget.decode().then(done, done)
          }}
          onError={() => setFailed(true)}
          className={PICTURE}
        />
      )}
    </>
  )
}
