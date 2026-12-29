import { CircleDotDashedIcon } from 'lucide-react'
import { type ReactNode, type Ref, useEffect, useRef, useState } from 'react'

import { useMediaUrls, videoSources } from '@/components/media-urls'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { errorMessage } from '@/lib/api/errors'
import type { AssetKind, AssetTrim } from '@/lib/api/schema.gen'
import { playedOf } from '@/lib/trim'
import { hasOriginal, useLongWait, useVideo } from '@/lib/video'
import { m } from '@/paraglide/messages'

import { GLASS } from './toolbar-button'
import type { LivePhoto } from './use-live-photo'
import { usePart } from './use-part'
import type { Quality } from './use-player'

/**
 * What the viewer shows of an asset: `still`, the photo stage, over which a video plays, and a Live Photo moves on
 * request.
 */
export function Media({
  assetId,
  version,
  trim,
  kind,
  live,
  player,
  quality,
  still,
}: {
  assetId: string
  /** The asset's thumbhash. */
  version?: string | null
  /** How the video is trimmed, for somebody who may see all of it. */
  trim?: AssetTrim | null
  kind: AssetKind | undefined
  live?: LivePhoto
  /** Gets the video once it can play. */
  player?: Ref<HTMLVideoElement>
  /** The version to play; without it nothing offers another one. */
  quality?: Quality
  still: ReactNode
}) {
  if (kind === 'video')
    return (
      <VideoStage assetId={assetId} version={version} trim={trim} player={player} quality={quality} still={still} />
    )
  if (live) return <LiveStage live={live} still={still} />
  return still
}

const NOTICE = 'flex items-center gap-2 rounded-full bg-scrim px-4 py-2 text-sm text-scrim-foreground backdrop-blur-sm'

/** Whether every megabyte counts on this connection, as far as the browser tells. */
function isMetered(): boolean {
  const connection = 'connection' in navigator ? navigator.connection : undefined
  if (typeof connection !== 'object' || connection === null) return false
  return (
    ('saveData' in connection && connection.saveData === true) ||
    ('type' in connection && connection.type === 'cellular')
  )
}

function VideoStage({
  assetId,
  version,
  trim,
  player,
  quality,
  still,
}: {
  assetId: string
  version: string | null | undefined
  trim: AssetTrim | null | undefined
  player: Ref<HTMLVideoElement> | undefined
  quality: Quality | undefined
  still: ReactNode
}) {
  const urls = useMediaUrls()
  const { extent, offsetMs, part } = playedOf(trim, version)
  const sources = videoSources(urls, assetId, extent)
  const { state, src, fail, retry } = useVideo(sources)
  const original = quality?.original ?? false
  const resume = quality?.resume
  // A version that takes over plays on if the other one did.
  const [playing, setPlaying] = useState(false)
  const [begun, setBegun] = useState<string>()
  const kept = usePart(part, true)
  // Where in the whole video it was, for when another trim shows.
  const place = useRef<{ light: string; seconds: number }>(undefined)
  const looking = useRef<{ light: string; controller: AbortController }>(undefined)
  useEffect(() => () => looking.current?.controller.abort(), [])

  const url = original ? sources.best : src
  const at = url && resume ? `${url}#t=${resume.at}` : url
  const lookForOriginal = () => {
    if (!quality || state.status !== 'playable' || state.from !== 'light' || original) return
    if (looking.current?.light === sources.light) return
    looking.current?.controller.abort()
    const controller = new AbortController()
    looking.current = { light: sources.light, controller }
    void hasOriginal(sources.best, controller.signal).then((has) => {
      if (has && !controller.signal.aborted) quality.offerOriginal()
    })
  }

  return (
    <div className="relative size-full">
      <div inert={at !== undefined} className="size-full">
        {still}
      </div>
      {at && (
        <video
          ref={player}
          src={at}
          // Chrome paints a video without one grey until its first picture is there.
          poster={resume?.picture ?? urls.preview(assetId, version)}
          controls
          playsInline
          preload={isMetered() ? 'metadata' : 'auto'}
          // Not `autoPlay`, which waits until all of it would come in time.
          onLoadStart={(event) => {
            if (playing) event.currentTarget.play().catch(() => undefined)
          }}
          onLoadedMetadata={({ currentTarget: video }) => {
            const before = place.current
            if (before && before.light !== sources.light)
              video.currentTime = Math.max(0, before.seconds - offsetMs / 1000, (part?.startMs ?? 0) / 1000)
            else if (part && !resume) video.currentTime = part.startMs / 1000
          }}
          onTimeUpdate={(event) => {
            kept.onTimeUpdate(event)
            const video = event.currentTarget
            // It is put back to the beginning when it gets another address.
            if (video.readyState === 0) return
            place.current = { light: sources.light, seconds: video.currentTime + offsetMs / 1000 }
          }}
          onSeeking={kept.onSeeking}
          onPlay={(event) => {
            kept.onPlay(event)
            setPlaying(true)
          }}
          onPause={() => setPlaying(false)}
          onLoadedData={() => setBegun(at)}
          // Only now, so that nothing shares the line with the beginning.
          onPlaying={lookForOriginal}
          onError={() => {
            if (original) quality?.refuseOriginal()
            else if (begun !== at) fail()
          }}
          className="absolute inset-0 size-full object-contain outline-none focus-visible:ring-3 focus-visible:ring-ring"
        />
      )}
      {!at && state.status === 'preparing' && (
        <div className="absolute inset-0 flex items-center justify-center">
          <p role="status" className={NOTICE}>
            <Spinner aria-hidden />
            {m.video_preparing()}
          </p>
        </div>
      )}
      {!at && state.status === 'failed' && (
        <div className="absolute inset-0 flex items-center justify-center p-4">
          <div role="alert" className={NOTICE}>
            <span>{errorMessage(state.error)}</span>
            <Button variant="secondary" size="xs" onClick={retry}>
              {m.error_retry()}
            </Button>
          </div>
        </div>
      )}
    </div>
  )
}

const prefersReducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/** The badge of a Live Photo: hovering it plays the motion for as long as the pointer stays, pressing it once. */
export function LiveBadge({ live }: { live: LivePhoto }) {
  const loading = useLongWait(live.motion !== 'still' && !live.moving && live.state.status !== 'failed')
  return (
    <Button
      variant="ghost"
      size="sm"
      aria-label={m.viewer_live_play()}
      onPointerEnter={(event) => {
        if (event.pointerType === 'mouse' && !prefersReducedMotion()) live.play('hover')
      }}
      onPointerLeave={() => {
        if (live.motion === 'hover') live.stop()
      }}
      onClick={() => live.play('once')}
      className={`${GLASS} h-10 rounded-full px-3 text-xs font-semibold tracking-wide uppercase`}
    >
      {loading ? <Spinner aria-hidden /> : <CircleDotDashedIcon aria-hidden />}
      {m.viewer_live()}
    </Button>
  )
}

/** A Live Photo's still with its motion video over it, which fades in while it plays. */
function LiveStage({ live, still }: { live: LivePhoto; still: ReactNode }) {
  return (
    <div className="relative size-full">
      {still}
      {live.src && (
        <video
          ref={live.video}
          src={live.src}
          muted
          playsInline
          preload="auto"
          aria-hidden
          onPlaying={() => live.setMoving(true)}
          onPause={() => live.setMoving(false)}
          onEnded={live.stop}
          onError={live.fail}
          data-playing={live.moving ? '' : undefined}
          className="pointer-events-none absolute inset-0 size-full object-contain opacity-0 transition-opacity duration-200 data-[playing]:opacity-100 motion-reduce:transition-none"
        />
      )}
      {live.state.status === 'failed' && live.motion !== 'still' && (
        <div className="absolute inset-x-0 top-16 flex justify-center p-4">
          <p role="alert" className={NOTICE}>
            {errorMessage(live.state.error)}
          </p>
        </div>
      )}
    </div>
  )
}
