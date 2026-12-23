import { CircleDotDashedIcon } from 'lucide-react'
import { type ReactNode, type Ref, useState } from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { errorMessage } from '@/lib/api/errors'
import type { AssetKind } from '@/lib/api/schema.gen'
import { browserCodecs, useVideo } from '@/lib/video'
import { m } from '@/paraglide/messages'

import { GLASS } from './toolbar-button'
import type { LivePhoto } from './use-live-photo'

/**
 * What the viewer shows of an asset: a video plays, a Live Photo moves over its still on request, anything else is
 * `still`, the photo stage, which also stands in while a video is not ready.
 */
export function Media({
  assetId,
  version,
  kind,
  live,
  player,
  still,
}: {
  assetId: string
  /** The asset's thumbhash. */
  version?: string | null
  kind: AssetKind | undefined
  live?: LivePhoto
  /** Gets the video once it can play. */
  player?: Ref<HTMLVideoElement>
  still: ReactNode
}) {
  if (kind === 'video') return <VideoStage assetId={assetId} version={version} player={player} still={still} />
  if (live) return <LiveStage live={live} still={still} />
  return still
}

const NOTICE = 'flex items-center gap-2 rounded-full bg-scrim px-4 py-2 text-sm text-scrim-foreground backdrop-blur-sm'

function VideoStage({
  assetId,
  version,
  player,
  still,
}: {
  assetId: string
  version?: string | null
  player: Ref<HTMLVideoElement> | undefined
  still: ReactNode
}) {
  const urls = useMediaUrls()
  const url = urls.video(assetId, browserCodecs())
  const { state, retry } = useVideo(url)
  if (state.status === 'ready') {
    return (
      <div className="relative size-full">
        <video
          ref={player}
          src={url}
          poster={urls.preview(assetId, version)}
          controls
          playsInline
          preload="metadata"
          className="absolute inset-0 size-full object-contain outline-none focus-visible:ring-3 focus-visible:ring-ring"
        />
      </div>
    )
  }
  return (
    <div className="relative size-full">
      {still}
      {state.status === 'preparing' && (
        <div className="absolute inset-0 flex items-center justify-center">
          <p role="status" className={NOTICE}>
            <Spinner aria-hidden />
            {m.video_preparing()}
          </p>
        </div>
      )}
      {state.status === 'failed' && (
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
  const loading = live.motion !== 'still' && (live.state.status === 'checking' || live.state.status === 'preparing')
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
  const [playing, setPlaying] = useState(false)
  return (
    <div className="relative size-full">
      {still}
      {live.state.status === 'ready' && (
        <video
          ref={live.video}
          src={live.url}
          muted
          playsInline
          preload="auto"
          aria-hidden
          onPlaying={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onEnded={live.stop}
          data-playing={playing ? '' : undefined}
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
