import type { ReactNode } from 'react'

import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { previewUrl, videoUrl } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { AssetKind } from '@/lib/api/schema.gen'
import { browserCodecs, useVideo } from '@/lib/video'
import { m } from '@/paraglide/messages'

/**
 * What the viewer shows of an asset: a video plays, anything else is `still`, the photo stage, which also stands in
 * while a video is not ready.
 */
export function Media({ assetId, kind, still }: { assetId: string; kind: AssetKind | undefined; still: ReactNode }) {
  if (kind === 'video') return <VideoStage assetId={assetId} still={still} />
  return still
}

const NOTICE = 'flex items-center gap-2 rounded-full bg-scrim px-4 py-2 text-sm text-scrim-foreground backdrop-blur-sm'

function VideoStage({ assetId, still }: { assetId: string; still: ReactNode }) {
  const url = videoUrl(assetId, browserCodecs())
  const { state, retry } = useVideo(url)
  if (state.status === 'ready') {
    return (
      <div className="relative size-full">
        <video
          src={url}
          poster={previewUrl(assetId)}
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
