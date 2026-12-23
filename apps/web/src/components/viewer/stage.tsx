import { useState } from 'react'

import { useMediaUrls } from '@/components/media-urls'
import { Spinner } from '@/components/ui/spinner'
import { m } from '@/paraglide/messages'

/** The thumbnail at once, then the preview over it once it has loaded; `version` is the asset's thumbhash. */
export function Stage({ assetId, version }: { assetId: string; version?: string | null }) {
  const urls = useMediaUrls()
  const [thumbnail, setThumbnail] = useState<'loading' | 'loaded' | 'failed'>('loading')
  const [preview, setPreview] = useState<'loading' | 'loaded' | 'failed'>('loading')
  return (
    <div className="relative size-full">
      {thumbnail !== 'failed' && (
        <img
          src={urls.thumbnail(assetId, version)}
          alt=""
          draggable={false}
          onLoad={() => setThumbnail('loaded')}
          onError={() => setThumbnail('failed')}
          className="absolute inset-0 size-full object-contain"
        />
      )}
      {preview !== 'failed' && (
        <img
          src={urls.preview(assetId, version)}
          alt=""
          draggable={false}
          onLoad={() => setPreview('loaded')}
          onError={() => setPreview('failed')}
          className="absolute inset-0 size-full object-contain opacity-0 transition-opacity data-[loaded]:opacity-100"
          data-loaded={preview === 'loaded' ? '' : undefined}
        />
      )}
      {preview === 'loading' && thumbnail !== 'loaded' && (
        <div className="absolute inset-0 flex items-center justify-center">
          <Spinner className="size-6 text-muted-foreground" />
        </div>
      )}
      {preview === 'failed' && thumbnail === 'failed' && (
        <p className="absolute inset-0 flex items-center justify-center text-muted-foreground">
          {m.viewer_preview_unavailable()}
        </p>
      )}
    </div>
  )
}
