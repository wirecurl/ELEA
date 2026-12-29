import { DownloadIcon } from 'lucide-react'
import { cn } from 'cn'

import { IconLink } from '@/components/icon-button'
import { useMediaUrls } from '@/components/media-urls'
import { blockedStarKeys } from '@/components/labels/use-star-keys'
import { EntryButton } from '@/components/selection/entry-buttons'
import { LiveBadge, Media } from '@/components/viewer/media'
import { PictureNote } from '@/components/viewer/picture-note'
import { Stage } from '@/components/viewer/stage'
import { ViewerSurface } from '@/components/viewer/surface'
import { GLASS, TOOLBAR_BUTTON } from '@/components/viewer/toolbar-button'
import { useLivePhoto } from '@/components/viewer/use-live-photo'
import { usePlayer } from '@/components/viewer/use-player'
import { hiddenOriginalUrl } from '@/lib/api/endpoints'
import type { TimelineAsset } from '@/lib/api/schema.gen'
import { type ActionEntry, runShortcut } from '@/lib/entries'
import { formatWallClock } from '@/lib/format'
import { savingClick, savingOf } from '@/lib/made-download'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

/** A photo or video the user hides, from edge to edge, with what can be done with it there. */
export function HiddenViewer({
  asset,
  state,
  previous,
  next,
  entries,
  onShow,
  onClose,
}: {
  asset: TimelineAsset
  /** Such as that it is in the trash. */
  state?: string
  previous?: TimelineAsset
  next?: TimelineAsset
  entries: readonly ActionEntry[]
  onShow: (id: string) => void
  onClose: () => void
}) {
  const urls = useMediaUrls()
  const live = useLivePhoto(asset.id, asset.livePhoto)
  const { ref: video, player, quality } = usePlayer(asset.id)
  const isVideo = asset.kind === 'video'
  const original = hiddenOriginalUrl(asset.id)
  const kind = isVideo ? m.tile_video() : m.tile_photo()
  const taken = asset.capture ? formatWallClock(asset.capture.local) : undefined
  const about = [taken, state].filter((text) => text !== undefined)

  return (
    <ViewerSurface
      label={taken ? m.viewer_title_dated({ kind, date: taken }) : kind}
      assetId={asset.id}
      aspect={asset.aspectRatio}
      zoomable={!isVideo}
      mediaControls={isVideo}
      tileId={asset.id}
      ground={(asset.thumbhash && thumbhashUrl(asset.thumbhash)) || urls.thumbnail(asset.id)}
      note={<PictureNote>{player?.note}</PictureNote>}
      player={player}
      previous={previous}
      next={next}
      onShow={onShow}
      onClose={onClose}
      onKey={(event) => runShortcut([entries, blockedStarKeys(m.stars_hidden())], event)}
      menu={[
        entries,
        [
          {
            key: 'download',
            label: m.viewer_download(),
            icon: DownloadIcon,
            ...savingOf(asset.kind, original),
          },
        ],
      ]}
      badges={
        (live || player || about.length > 0) && (
          <>
            {live && <LiveBadge live={live} />}
            {player?.button}
            {about.length > 0 && (
              <p className={`${GLASS} flex min-h-10 min-w-0 items-center rounded-full px-4 text-sm`}>
                <span className="truncate">{about.join(' · ')}</span>
              </p>
            )}
          </>
        )
      }
      actions={
        <div className={`${GLASS} flex items-center gap-0.5 rounded-full p-0.5`}>
          {entries.map((entry) => (
            <EntryButton key={entry.key} entry={entry} className="rounded-full max-sm:size-11" />
          ))}
          <IconLink
            size="icon-lg"
            label={m.viewer_download()}
            render={<a href={original} download onClick={savingClick(asset.kind, original)} />}
            className={cn(TOOLBAR_BUTTON, 'max-sm:size-11')}
          >
            <DownloadIcon />
          </IconLink>
        </div>
      }
    >
      <Media
        key={asset.id}
        assetId={asset.id}
        version={asset.thumbhash}
        kind={asset.kind}
        live={live}
        player={video}
        quality={quality}
        still={<Stage assetId={asset.id} version={asset.thumbhash} />}
      />
    </ViewerSurface>
  )
}
