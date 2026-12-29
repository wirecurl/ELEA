import { Link } from '@tanstack/react-router'
import { useState } from 'react'

import { timelineAssetLink } from '@/components/timeline/tile-link'
import { Button } from '@/components/ui/button'
import { Stage } from '@/components/viewer/stage'
import { ViewerSurface } from '@/components/viewer/surface'
import { GLASS } from '@/components/viewer/toolbar-button'
import type { ShortcutsOf } from '@/hooks/use-shortcuts'
import { ShortcutsDialog } from '@/components/shortcuts'
import { useMediaUrls } from '@/components/media-urls'
import { type ActionEntry, runShortcut } from '@/lib/entries'
import { formatWallClock } from '@/lib/format'
import { batchText, duplicateText, type SentFile } from '@/lib/guests/owner'
import { asksForShortcuts, HELP_KEY } from '@/lib/shortcuts'
import { thumbhashUrl } from '@/lib/thumbhash'
import { TOGGLE_KEY } from '@/lib/zoom'
import { m } from '@/paraglide/messages'

import { DecisionButton } from './decision-button'
import { DECISION_KEYS } from './use-guest-decision'

const viewerShortcuts: ShortcutsOf = () => [
  {
    title: m.shortcuts_viewer(),
    items: [
      { keys: [DECISION_KEYS.accept], label: m.guests_accept() },
      { keys: [DECISION_KEYS.refuse], label: m.guests_refuse() },
      { keys: ['ArrowLeft', 'ArrowRight'], label: m.shortcuts_step() },
      { keys: ['+', '-', '0', TOGGLE_KEY], label: m.zoom_keys() },
      { keys: ['Shift+F10'], label: m.shortcuts_menu() },
      { keys: [HELP_KEY], label: m.shortcuts_title() },
      { keys: ['Escape'], label: m.ui_close() },
    ],
  },
]

const NOTICE = `${GLASS} max-w-full rounded-full px-4 py-2 text-sm`

/** What a guest sent, from edge to edge, with the decision about it. */
export function GuestViewer({
  file,
  previous,
  next,
  entries,
  onShow,
  onClose,
}: {
  file: SentFile
  previous?: SentFile
  next?: SentFile
  entries: readonly ActionEntry[]
  onShow: (id: string) => void
  onClose: () => void
}) {
  const urls = useMediaUrls()
  const [helpOpen, setHelpOpen] = useState(false)
  const ready = file.state === 'ready'
  const kind = file.kind === 'video' ? m.tile_video() : m.tile_photo()
  const taken = file.takenAt ? formatWallClock(file.takenAt) : undefined
  const duplicate = duplicateText(file)
  return (
    <ViewerSurface
      label={taken ? m.viewer_title_dated({ kind, date: taken }) : kind}
      assetId={file.id}
      aspect={file.width && file.height ? file.width / file.height : 1}
      zoomable={ready && file.kind === 'image'}
      mediaControls={ready && file.kind === 'video'}
      tileId={file.id}
      ground={(file.thumbhash && thumbhashUrl(file.thumbhash)) || urls.thumbnail(file.id)}
      previous={previous}
      next={next}
      onShow={onShow}
      onClose={onClose}
      onKey={(event) => {
        if (!asksForShortcuts(event)) return runShortcut([entries], event)
        setHelpOpen(true)
        return true
      }}
      menu={[entries]}
      badges={
        <div className={`${GLASS} flex min-h-10 min-w-0 flex-col justify-center rounded-3xl px-4 py-1 text-sm`}>
          <p className="truncate">
            {[m.guest_named({ name: file.batch.guestName }), taken].filter(Boolean).join(' · ')}
          </p>
          <p className="truncate text-xs text-muted-foreground">{batchText(file.batch)}</p>
        </div>
      }
      actions={
        <div className={`${GLASS} flex items-center gap-0.5 rounded-full p-0.5`}>
          {entries.map((entry) => (
            <DecisionButton key={entry.key} entry={entry} />
          ))}
          <ShortcutsDialog open={helpOpen} onOpenChange={setHelpOpen} sections={viewerShortcuts()} />
        </div>
      }
      footer={
        duplicate !== undefined &&
        file.duplicate && (
          <div className={`${NOTICE} flex items-center gap-2`}>
            <span className="truncate">{duplicate}</span>
            <Button
              size="xs"
              variant="secondary"
              nativeButton={false}
              render={
                file.duplicate.trashed ? (
                  <Link to="/trash" />
                ) : (
                  <Link {...timelineAssetLink({ view: 'library', scope: 'all' }, file.duplicate.assetId)} />
                )
              }
            >
              {file.duplicate.trashed ? m.nav_trash() : m.guests_duplicate_show()}
            </Button>
          </div>
        )
      }
    >
      {!ready ? (
        <div className="flex size-full items-center justify-center p-4">
          <p className={NOTICE}>{file.state === 'checking' ? m.guests_checking() : m.guests_unreadable()}</p>
        </div>
      ) : file.kind === 'video' ? (
        <GuestVideo key={file.id} file={file} />
      ) : (
        <Stage key={file.id} assetId={file.id} version={file.thumbhash} />
      )}
    </ViewerSurface>
  )
}

/** The video as it was sent: the server makes no version for every browser before it is taken in. */
function GuestVideo({ file }: { file: SentFile }) {
  const urls = useMediaUrls()
  const [failed, setFailed] = useState(false)
  if (failed) {
    return (
      <div className="relative size-full">
        <Stage assetId={file.id} version={file.thumbhash} />
        <div className="absolute inset-0 flex items-center justify-center p-4">
          <p
            role="alert"
            className="rounded-3xl bg-scrim px-4 py-2 text-center text-sm text-balance text-scrim-foreground"
          >
            {m.guests_video_unplayable()}
          </p>
        </div>
      </div>
    )
  }
  return (
    <video
      src={urls.video(file.id, [], {})}
      poster={urls.preview(file.id, file.thumbhash)}
      controls
      playsInline
      preload="metadata"
      onError={() => setFailed(true)}
      className="absolute inset-0 size-full object-contain outline-none focus-visible:ring-3 focus-visible:ring-ring"
    />
  )
}
