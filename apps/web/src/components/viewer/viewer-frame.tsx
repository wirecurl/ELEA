import { useQuery } from '@tanstack/react-query'
import { cn } from 'cn'
import { ColumnsIcon, EyeIcon, ImageIcon, InfoIcon, KeyboardIcon } from 'lucide-react'
import { type KeyboardEvent, useEffect, useRef, useState } from 'react'

import { useComparison } from '@/components/comparison/use-comparison'
import { useComparisonDialog } from '@/components/comparison/use-comparison-dialog'
import { LoadError } from '@/components/load-error'
import { useMediaUrls } from '@/components/media-urls'
import { EditBadge } from '@/components/photo-edit/edit-badge'
import { PEEK_KEY } from '@/components/photo-edit/use-peek'
import type { AssetChange } from '@/components/selection/action-asset'
import { ActionButton } from '@/components/selection/action-button'
import { EntryButton, MoreButton } from '@/components/selection/entry-buttons'
import { slideshowEntry, useAssetEntries } from '@/components/selection/use-asset-entries'
import { useStarKeys } from '@/components/labels/use-star-keys'
import { ShortcutsDialog } from '@/components/shortcuts'
import type { SlideshowOf } from '@/components/slideshow/slides'
import { useSlideshow } from '@/components/slideshow/use-slideshow'
import { Badge } from '@/components/ui/badge'
import { isApiError } from '@/lib/api/client'
import { assetQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Asset, TimelineAsset } from '@/lib/api/schema.gen'
import { useDrawnEdit } from '@/lib/drawn-edits'
import { type ActionEntry, type EntryGroups, runShortcut } from '@/lib/entries'
import { formatWallClock } from '@/lib/format'
import { asksForShortcuts, HELP_KEY, isShortcut } from '@/lib/shortcuts'
import { thumbhashUrl } from '@/lib/thumbhash'
import { m } from '@/paraglide/messages'

import { InfoPanel } from './info-panel'
import { LiveBadge, Media } from './media'
import { PictureNote } from './picture-note'
import { downloadOf, zoomOriginal } from './resource'
import { SIDE_BY_SIDE_KEY, SideBySide } from './side-by-side'
import { StagePictures } from './stage'
import { StackStrip } from './stack-strip'
import { type Neighbour, ViewerSurface } from './surface'
import { GLASS } from './toolbar-button'
import { useDisplaySwitch } from './use-display-switch'
import { useFaceTools } from './use-face-tools'
import { useLivePhoto } from './use-live-photo'
import { useOriginal } from './use-original'
import { usePlayer } from './use-player'
import { type StackOf, useStack } from './use-stack'
import { useSteadyPicture } from './use-steady-picture'
import { useTextTools } from './use-text-tools'
import { useVersions } from './use-versions'
import { INFO_KEY, viewerShortcuts } from './viewer-shortcuts'

const actionAsset = (asset: Asset) => ({
  id: asset.id,
  kind: asset.kind,
  libraryId: asset.libraryId,
  contributorId: asset.contributor.id,
  favourite: asset.favourite,
  archived: asset.archived,
  livePhoto: asset.livePhoto,
  capture: asset.capture,
  edit: asset.edit ?? null,
  trim: asset.trim ?? null,
})

/** Large enough for a finger on phones, where the bar is at the foot. */
const BUTTON = 'rounded-full max-sm:size-11'
const BAR = `${GLASS} flex items-center gap-0.5 rounded-full p-0.5`

/** An asset of the user's libraries in the viewer, with what can be done to it and its info. */
export function ViewerFrame({
  assetId,
  gridId = assetId,
  place,
  current,
  stack,
  previous,
  next,
  find,
  leaveAfter,
  here,
  onShow,
  onClose,
}: {
  assetId: string
  /** The asset the grid shows for it: itself, or the one its stack is shown as. */
  gridId?: string
  /** The place the viewer steps through, as a slideshow does from the asset on. */
  place: SlideshowOf
  /** The asset as the grid lists it, shown until the asset itself has loaded. */
  current?: TimelineAsset
  /** The stack it is in, as the grid's view shows it, to step through its assets. */
  stack?: StackOf
  /** The assets before and after it; absent at the ends and while they load. */
  previous?: Neighbour
  next?: Neighbour
  /** What was searched for, to mark it in the text of the photo. */
  find?: string
  /** Changes that take the asset out of the grid; after them the viewer moves on to a neighbour. */
  leaveAfter: readonly AssetChange[]
  /** What only the place offers, such as making it the cover of an album. */
  here?: readonly ActionEntry[]
  onShow: (id: string) => void
  onClose: () => void
}) {
  const [infoOpen, setInfoOpen] = useState(false)
  const [helpOpen, setHelpOpen] = useState(false)
  const [compared, setCompared] = useState<string>()
  const asset = useQuery(assetQuery(assetId))
  const urls = useMediaUrls()
  const stacked = useStack(stack, assetId)
  const listed = current ?? stacked.current
  const versions = useVersions(assetId, asset.data)
  const held = useDrawnEdit(assetId)
  const drawn = versions.picture ?? held
  // An edited photo stands still.
  const live = useLivePhoto(assetId, !drawn && (asset.data?.livePhoto ?? false))

  const version = listed ? listed.thumbhash : asset.data?.thumbhash
  const picture = useSteadyPicture(
    {
      assetId,
      thumbnail: versions.picture?.url ?? urls.thumbnail(assetId, version),
      preview: versions.picture?.url ?? urls.preview(assetId, version),
      aspect:
        drawn?.aspect ??
        listed?.aspectRatio ??
        (asset.data?.width && asset.data.height ? asset.data.width / asset.data.height : undefined),
    },
    drawn !== undefined,
  )

  const original = useOriginal(assetId, asset.data, drawn?.edit)

  const still = !live?.moving
  const faces = useFaceTools(asset.data, {
    image: (asset.data?.kind ?? listed?.kind) === 'image',
    still,
    // The server moves the faces along with its own picture.
    elsewhere: original.shown || drawn !== undefined,
  })
  const text = useTextTools(asset.data, { still: still && !drawn, compared: original.shown, find })

  const display = useDisplaySwitch(asset.data)
  const { ref: video, player, quality } = usePlayer(asset.data?.trim?.renderingId ?? assetId)

  // The neighbours while the asset was in the grid: an archived asset leaves it before the change is confirmed.
  const placed = useRef({ previous, next })
  useEffect(() => {
    if (listed) placed.current = { previous, next }
  })
  const leave = (change: AssetChange) => {
    // Hiding takes the whole stack along.
    const inStack = change === 'hidden' ? undefined : (stacked.next ?? stacked.previous)
    const target = inStack ?? placed.current.next ?? placed.current.previous
    if (target) onShow(target.id)
    else onClose()
  }

  const slideshow = useSlideshow(place, onShow)
  const stars = useStarKeys([assetId])

  const showOriginal = () => {
    original.toggle()
    live?.stop()
  }
  const showSideBySide = () => {
    // Without another picture, the note says so.
    if (!original.exists) return showOriginal()
    original.retry()
    setCompared(assetId)
    live?.stop()
  }
  const shown = asset.data ? [actionAsset(asset.data)] : []
  const compare = useComparisonDialog()
  const comparison = useComparison(shown, {
    show: compare.show,
    onTrashed: (ids) => ids.includes(assetId) && leaveAfter.includes('trashed') && leave('trashed'),
  })
  const { actions, entries, groups, keys, dialogs } = useAssetEntries({
    assets: shown,
    onTrim: player?.pause,
    onDone: (change) => leaveAfter.includes(change) && leave(change),
    here,
    people: faces.people,
    labelsBeside: true,
    look: [
      ...(player ? [player.entry] : []),
      ...(original.exists
        ? [
            {
              key: 'original',
              label: original.on ? m.viewer_edited_show() : m.edit_compare(),
              icon: ImageIcon,
              shortcut: PEEK_KEY,
              run: showOriginal,
            },
            {
              key: 'side-by-side',
              label: m.viewer_side_by_side(),
              icon: ColumnsIcon,
              shortcut: SIDE_BY_SIDE_KEY,
              run: showSideBySide,
            },
          ]
        : []),
      {
        key: 'view',
        label: m.menu_view(),
        icon: EyeIcon,
        groups: [
          [
            ...(versions.entry ? [versions.entry] : []),
            slideshowEntry(() => {
              live?.stop()
              slideshow.start({ from: gridId })
            }),
            ...comparison.look,
          ],
          [...text.entries, ...faces.names, ...display],
          [
            {
              key: 'shortcuts',
              label: m.shortcuts_title(),
              icon: KeyboardIcon,
              shortcut: HELP_KEY,
              run: () => setHelpOpen(true),
            },
          ],
        ],
      },
    ],
    download: asset.data && downloadOf(asset.data),
  })
  // While it loads, there is nothing to do with it yet.
  const menu: EntryGroups = asset.data ? groups : [faces.names]

  const tools = [...text.tools, ...faces.tools]

  const onKey = (event: KeyboardEvent) => {
    // Held, it shows the original only for that long, so it comes before its entry in the menu.
    if (original.onKey(event)) live?.stop()
    else if (asset.data?.kind === 'image' && isShortcut(event, SIDE_BY_SIDE_KEY)) showSideBySide()
    else if (text.onKey(event)) return true
    else if (isShortcut(event, INFO_KEY)) setInfoOpen((open) => !open)
    else if (asksForShortcuts(event)) setHelpOpen(true)
    else return runShortcut([...(asset.data ? [...keys, [comparison.entry]] : menu), stars], event)
    return true
  }

  const ground = drawn?.url ?? ((version && thumbhashUrl(version)) || urls.thumbnail(assetId))
  const kind = (asset.data?.kind ?? listed?.kind) === 'video' ? m.tile_video() : m.tile_photo()
  const label = asset.data?.capture
    ? m.viewer_title_dated({ kind, date: formatWallClock(asset.data.capture.local) })
    : kind
  const edited = original.exists || (!versions.picture && asset.data?.edit != null)
  const raw = listed?.raw ?? asset.data?.resources.some((resource) => resource.cameraRaw)

  return (
    <ViewerSurface
      label={label}
      assetId={assetId}
      aspect={picture.aspect}
      zoomable={(asset.data?.kind ?? listed?.kind) === 'image'}
      clear={(asset.data?.kind ?? listed?.kind) === 'video' || versions.isOpen}
      original={asset.data && !drawn ? zoomOriginal(asset.data) : undefined}
      comparison={original.comparison}
      note={
        player ? (
          <PictureNote>{player.note}</PictureNote>
        ) : (
          <>
            {original.note}
            {versions.note}
          </>
        )
      }
      player={player}
      tileId={gridId}
      ground={ground}
      previous={previous}
      next={next}
      onShow={onShow}
      onClose={onClose}
      onKey={onKey}
      badges={
        (live || raw || edited || player) && (
          <>
            {edited && <EditBadge state={drawn ? 'ready' : asset.data?.edit?.state} button={original.peek.button} />}
            {live && <LiveBadge live={live} />}
            {player?.button}
            {raw && (
              <Badge className={`${GLASS} h-10 rounded-full px-3 font-semibold text-foreground`}>{m.tile_raw()}</Badge>
            )}
          </>
        )
      }
      actions={
        <div className="flex items-center gap-2 max-sm:flex-col">
          {tools.length > 0 && (
            <div className={BAR}>
              {tools.map((entry) => (
                <EntryButton key={entry.key} entry={entry} className={BUTTON} />
              ))}
            </div>
          )}
          <div className={BAR}>
            {asset.data && (
              <>
                {[entries.favourite, entries.editor, entries.album, entries.trash].map(
                  (entry) => entry && <EntryButton key={entry.key} entry={entry} className={BUTTON} />,
                )}
                <MoreButton groups={menu} className={BUTTON} />
              </>
            )}
            {text.button(BUTTON)}
            <ActionButton
              label={m.viewer_info()}
              shortcut={INFO_KEY}
              icon={InfoIcon}
              pressed={infoOpen}
              className={BUTTON}
              onClick={() => setInfoOpen((open) => !open)}
            />
            {dialogs}
            {versions.dialogs}
            {compare.dialog}
            {text.dialog}
            {slideshow.dialog}
            {asset.data && (
              <SideBySide
                open={compared === assetId && original.exists}
                original={original.comparison}
                edited={{
                  thumbnail: picture.thumbnail,
                  preview: picture.preview,
                  thumbhash: drawn ? undefined : version,
                  pixels: drawn
                    ? { width: drawn.image.naturalWidth, height: drawn.image.naturalHeight }
                    : { width: asset.data.width ?? 0, height: asset.data.height ?? 0 },
                  full: drawn ? undefined : zoomOriginal(asset.data),
                }}
                failed={original.failed}
                onClose={() => setCompared(undefined)}
                onKey={(event) => runShortcut([stars], event)}
              />
            )}
            <ShortcutsDialog open={helpOpen} onOpenChange={setHelpOpen} sections={viewerShortcuts()} />
          </div>
        </div>
      }
      menu={menu}
      footer={
        versions.strip ||
        (stacked.data && stacked.data.assets.length > 1 && (
          <StackStrip stack={stacked.data} assetId={assetId} onShow={onShow} />
        ))
      }
      panel={
        <InfoPanel
          asset={asset.data}
          onEdit={() => (actions.edit ?? actions.trim)?.()}
          onHistory={() => (actions.edit ?? actions.trim)?.(true)}
          onCorrectTime={actions.askCaptureTime}
          onCorrectLocation={actions.askLocation}
          onPlaceFace={faces.begin}
          onMarkFace={faces.mark}
          onClose={() => setInfoOpen(false)}
        />
      }
      panelOpen={infoOpen && !faces.tool}
      marks={
        faces.tool
          ? undefined
          : (shown) => (
              <>
                {faces.marks?.(shown)}
                {text.marks?.(shown)}
              </>
            )
      }
      tool={faces.tool}
      onCancel={faces.tool ? faces.end : versions.close}
    >
      {asset.isError ? (
        <div className="flex size-full items-center justify-center p-4">
          <div className="w-full max-w-md">
            {isApiError(asset.error, 'asset_not_found') ? (
              <p className="text-center text-muted-foreground">{errorMessage(asset.error)}</p>
            ) : (
              <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
            )}
          </div>
        </div>
      ) : (
        <Media
          key={assetId}
          assetId={assetId}
          version={version}
          trim={asset.data?.trim}
          kind={asset.data?.kind ?? listed?.kind}
          live={live}
          player={video}
          quality={quality}
          still={
            <>
              <div className={cn('size-full', original.shown && 'invisible')}>
                <StagePictures thumbnail={picture.thumbnail} preview={picture.preview} />
              </div>
              {original.image}
            </>
          }
        />
      )}
    </ViewerSurface>
  )
}
