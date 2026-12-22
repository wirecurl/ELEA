import { CircleDotDashedIcon } from 'lucide-react'
import { type ReactNode, useEffect, useRef, useState } from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { errorMessage } from '@/lib/api/errors'
import type { AssetKind } from '@/lib/api/schema.gen'
import { browserCodecs, useVideo } from '@/lib/video'
import { m } from '@/paraglide/messages'

/**
 * What the viewer shows of an asset: a video plays, a Live Photo moves on request, anything else is `still`, the
 * photo stage, which also stands in while a video is not ready.
 */
export function Media({
  assetId,
  kind,
  live,
  still,
}: {
  assetId: string
  kind: AssetKind | undefined
  live: boolean
  still: ReactNode
}) {
  if (kind === 'video') return <VideoStage assetId={assetId} still={still} />
  if (live) return <LivePhoto assetId={assetId} still={still} />
  return still
}

const NOTICE = 'flex items-center gap-2 rounded-full bg-scrim px-4 py-2 text-sm text-scrim-foreground backdrop-blur-sm'

function VideoStage({ assetId, still }: { assetId: string; still: ReactNode }) {
  const urls = useMediaUrls()
  const url = urls.video(assetId, browserCodecs())
  const { state, retry } = useVideo(url)
  if (state.status === 'ready') {
    return (
      <div className="relative size-full">
        <video
          src={url}
          poster={urls.preview(assetId)}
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

type Motion = 'still' | 'hover' | 'once'

const prefersReducedMotion = () => window.matchMedia('(prefers-reduced-motion: reduce)').matches

/**
 * A Live Photo with its badge: hovering the badge plays the motion video for as long as the pointer stays, pressing
 * it plays the video once, muted. The video is asked for only when it is first wanted.
 */
function LivePhoto({ assetId, still }: { assetId: string; still: ReactNode }) {
  const [motion, setMotion] = useState<Motion>('still')
  const [wanted, setWanted] = useState(false)
  const [playing, setPlaying] = useState(false)
  const video = useRef<HTMLVideoElement>(null)
  const url = useMediaUrls().video(assetId, browserCodecs())
  const { state, retry } = useVideo(wanted ? url : undefined)

  useEffect(() => {
    const element = video.current
    if (!element) return
    if (motion === 'still') {
      element.pause()
      return
    }
    element.currentTime = 0
    element.play().catch(() => setMotion('still'))
  }, [motion, state.status])

  const play = (how: Motion) => {
    if (state.status === 'failed') retry()
    setWanted(true)
    setMotion(how)
  }
  const loading = motion !== 'still' && (state.status === 'checking' || state.status === 'preparing')

  return (
    <div className="relative size-full">
      {still}
      {state.status === 'ready' && (
        <video
          ref={video}
          src={url}
          muted
          playsInline
          preload="auto"
          aria-hidden
          onPlaying={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onEnded={() => setMotion('still')}
          data-playing={playing ? '' : undefined}
          className="pointer-events-none absolute inset-0 size-full object-contain opacity-0 transition-opacity duration-200 data-[playing]:opacity-100 motion-reduce:transition-none"
        />
      )}
      <Button
        variant="ghost"
        size="xs"
        aria-label={m.viewer_live_play()}
        onPointerEnter={(event) => {
          if (event.pointerType === 'mouse' && !prefersReducedMotion()) play('hover')
        }}
        onPointerLeave={() => setMotion((current) => (current === 'hover' ? 'still' : current))}
        onClick={() => play('once')}
        className="absolute top-2 left-2 z-10 rounded-sm bg-scrim px-1.5 font-semibold tracking-wide text-scrim-foreground uppercase backdrop-blur-sm hover:bg-scrim hover:text-scrim-foreground sm:top-3 sm:left-3"
      >
        {loading ? <Spinner aria-hidden /> : <CircleDotDashedIcon aria-hidden />}
        {m.viewer_live()}
      </Button>
      {state.status === 'failed' && motion !== 'still' && (
        <div className="absolute inset-x-0 top-12 flex justify-center p-4">
          <p role="alert" className={NOTICE}>
            {errorMessage(state.error)}
          </p>
        </div>
      )}
    </div>
  )
}
