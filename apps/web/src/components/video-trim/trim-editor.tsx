import { useQuery } from '@tanstack/react-query'
import {
  ArrowLeftToLineIcon,
  ArrowRightToLineIcon,
  HistoryIcon,
  PauseIcon,
  PlayIcon,
  Redo2Icon,
  Undo2Icon,
  XIcon,
} from 'lucide-react'
import { type KeyboardEvent, useRef, useState } from 'react'

import { EDITOR_BAR, EditorDialog, EditorHistory, EditorTitle, type InEditorDialog } from '@/components/editor-dialog'
import { EntryMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { useMediaUrls, videoSources } from '@/components/media-urls'
import { ActionButton } from '@/components/selection/action-button'
import { ShortcutsDialog } from '@/components/shortcuts'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { shownResource } from '@/components/viewer/resource'
import { usePart } from '@/components/viewer/use-part'
import { useMediaQuery } from '@/hooks/use-media-query'
import { assetQuery } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Asset, VideoTrim } from '@/lib/api/schema.gen'
import { begin, canRedo, canUndo, changed, current, redone, type Session, settled, undone } from '@/lib/edit-steps'
import { formatSeconds, formatTenths } from '@/lib/format'
import { asksForShortcuts, isShortcut } from '@/lib/shortcuts'
import { delayOf, endingAt, isWhole, sameTrim, startingAt, wholeOf } from '@/lib/trim'
import { useVideo } from '@/lib/video'
import { m } from '@/paraglide/messages'

import { TrimHistory } from './trim-history'
import { TRIM_KEYS, trimShortcuts } from './trim-shortcuts'
import { type Edge, TrimStrip } from './trim-strip'
import { usePlace } from './use-place'
import { useVideoTrims } from './use-video-trims'

/** Chooses which part of a video shows, on the whole screen. The file stays as it is. */
export function TrimEditor({
  assetId,
  open,
  history,
  onOpenChange,
}: {
  assetId: string
  open: boolean
  /** Whether it opens with the history of the video. */
  history: boolean
  onOpenChange: (open: boolean) => void
}) {
  return (
    <EditorDialog open={open} onOpenChange={onOpenChange}>
      {(dialog) => <Loading assetId={assetId} history={history} {...dialog} />}
    </EditorDialog>
  )
}

function Loading({ assetId, ref, ...dialog }: { assetId: string; history: boolean } & InEditorDialog) {
  const asset = useQuery(assetQuery(assetId))
  const durationMs = asset.data && shownResource(asset.data)?.durationMs
  if (asset.data && durationMs) return <Editor ref={ref} asset={asset.data} durationMs={durationMs} {...dialog} />
  return (
    <div ref={ref} tabIndex={-1} className="flex min-h-0 flex-1 flex-col outline-none">
      <header className={EDITOR_BAR}>
        <IconButton size="icon-lg" label={m.ui_cancel()} onClick={dialog.onCancel}>
          <XIcon />
        </IconButton>
        <EditorTitle>{m.trim_title()}</EditorTitle>
      </header>
      <div className="flex flex-1 items-center justify-center p-4">
        {asset.isError ? (
          <LoadError error={asset.error} onRetry={() => void asset.refetch()} />
        ) : asset.data ? (
          <p className="max-w-md text-center text-muted-foreground">{m.trim_no_length()}</p>
        ) : (
          <Spinner role="status" aria-label={m.ui_loading()} />
        )}
      </div>
    </div>
  )
}

function Editor({
  asset,
  durationMs,
  history,
  onUnsaved,
  onCancel,
  onSaved,
  ref,
}: {
  asset: Asset
  /** That of the whole video. */
  durationMs: number
  history: boolean
} & InEditorDialog) {
  const { trim } = asset
  const before: VideoTrim = trim ? { startMs: trim.startMs, endMs: trim.endMs } : wholeOf(durationMs)
  const [session, setSession] = useState<Session<VideoTrim>>()
  const now = session ?? begin(before)
  const part = current(now).draft
  const [showsHistory, setShowsHistory] = useState(history)
  const [helpOpen, setHelpOpen] = useState(false)
  const wide = useMediaQuery('(min-width: 1280px)')
  const trims = useVideoTrims()

  const video = useRef<HTMLVideoElement>(null)
  const [playing, setPlaying] = useState(false)
  const [begun, setBegun] = useState<string>()
  const { state, src, fail, retry } = useVideo(videoSources(useMediaUrls(), asset.id, { whole: true }))
  const place = usePlace(video, playing)
  const kept = usePart(part, false)

  const update = (next: Session<VideoTrim>) => {
    if (trims.pending) return
    setSession(next)
    onUnsaved(!sameTrim(current(next).draft, before))
  }
  /** Shows the picture at the edge that moved. */
  const showEdge = (next: VideoTrim, edge: Edge) => {
    video.current?.pause()
    place.goTo(edge === 'start' ? next.startMs : next.endMs)
  }
  const change = (next: VideoTrim, edge?: Edge) => {
    if (sameTrim(next, part)) return
    update(changed(now, { draft: next, subject: edge }, Date.now()))
    showEdge(next, edge ?? 'start')
  }
  const go = (next: Session<VideoTrim>) => {
    const to = current(next).draft
    if (sameTrim(to, part)) return
    update(next)
    showEdge(to, to.startMs === part.startMs ? 'end' : 'start')
  }
  const placeNow = () => (video.current?.currentTime ?? 0) * 1000
  const startHere = () => change(startingAt(part, placeNow(), durationMs), 'start')
  const endHere = () => change(endingAt(part, placeNow(), durationMs), 'end')
  const settle = () => setSession((held) => held && settled(held, Date.now()))
  const toggle = () => {
    if (!video.current) return
    if (video.current.paused) void video.current.play().catch(() => undefined)
    else video.current.pause()
  }

  const save = async () => {
    if (trims.pending) return
    // Saved again, a part that could not be made is tried once more.
    const same = sameTrim(part, before) && trim?.state !== 'failed'
    const store = () => (isWhole(part, durationMs) ? trims.reset(asset.id) : trims.set(asset.id, part))
    if (same || (await store())) onSaved()
  }

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    // Not from a dialog over the editor.
    if (!(event.target instanceof Element && event.currentTarget.contains(event.target)) || event.defaultPrevented)
      return
    if (isShortcut(event, TRIM_KEYS.undo)) go(undone(now))
    else if (isShortcut(event, TRIM_KEYS.redo)) go(redone(now))
    else if (isShortcut(event, TRIM_KEYS.start)) startHere()
    else if (isShortcut(event, TRIM_KEYS.end)) endHere()
    else if (isShortcut(event, TRIM_KEYS.history)) setShowsHistory((shown) => !shown)
    else if (asksForShortcuts(event)) setHelpOpen(true)
    // Space presses a focused button.
    else if (event.key === ' ' && !event.target.closest('button, a')) toggle()
    else return
    event.preventDefault()
  }

  const delay = sameTrim(part, before) ? delayOf(trim) : undefined
  const ready = src !== undefined

  return (
    <div ref={ref} tabIndex={-1} className="flex min-h-0 flex-1 flex-col outline-none" onKeyDown={onKeyDown}>
      <header className={EDITOR_BAR}>
        <IconButton size="icon-lg" label={m.ui_cancel()} onClick={onCancel}>
          <XIcon />
        </IconButton>
        <EditorTitle>{m.trim_title()}</EditorTitle>
        <ActionButton
          label={m.edit_undo()}
          shortcut={TRIM_KEYS.undo}
          icon={Undo2Icon}
          inactive={!canUndo(now)}
          onClick={() => go(undone(now))}
        />
        <ActionButton
          label={m.edit_redo()}
          shortcut={TRIM_KEYS.redo}
          icon={Redo2Icon}
          inactive={!canRedo(now)}
          onClick={() => go(redone(now))}
        />
        <EntryMenu
          label={m.menu_more()}
          groups={[
            [
              {
                key: 'history',
                label: showsHistory ? m.edit_history_hide() : m.edit_history_show(),
                icon: HistoryIcon,
                shortcut: TRIM_KEYS.history,
                run: () => setShowsHistory((shown) => !shown),
              },
            ],
            [
              {
                key: 'reset',
                label: m.info_edit_reset(),
                icon: Undo2Icon,
                blocked: isWhole(part, durationMs) ? m.trim_is_whole() : undefined,
                run: () => change(wholeOf(durationMs)),
              },
            ],
          ]}
        />
        <ShortcutsDialog open={helpOpen} onOpenChange={setHelpOpen} sections={[trimShortcuts()]} />
        <Button className="ml-auto max-[16rem]:px-2" onClick={() => void save()} disabled={trims.pending}>
          {trims.pending && <Spinner data-icon="inline-start" />}
          {m.ui_save()}
        </Button>
      </header>
      <div className="flex min-h-0 flex-1">
        <EditorHistory wide={wide} open={showsHistory} onOpenChange={setShowsHistory}>
          <TrimHistory
            assetId={asset.id}
            durationMs={durationMs}
            part={part}
            onChoose={(next) => {
              change(next)
              if (!wide) setShowsHistory(false)
            }}
          />
        </EditorHistory>
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          <div className="relative min-h-0 flex-1">
            {src ? (
              <video
                ref={video}
                src={src}
                playsInline
                preload="auto"
                onClick={toggle}
                onLoadedData={() => {
                  setBegun(src)
                  place.goTo(part.startMs)
                }}
                onPlay={(event) => {
                  kept.onPlay(event)
                  setPlaying(true)
                }}
                onPause={() => setPlaying(false)}
                onTimeUpdate={kept.onTimeUpdate}
                onSeeked={place.onSeeked}
                onError={() => begun !== src && fail()}
                className="absolute inset-0 size-full object-contain p-2"
              />
            ) : (
              <div className="flex size-full items-center justify-center p-4 text-sm text-muted-foreground">
                {state.status === 'failed' ? (
                  <div role="alert" className="flex flex-col items-center gap-3 text-center">
                    {errorMessage(state.error)}
                    <Button variant="outline" size="sm" onClick={retry}>
                      {m.error_retry()}
                    </Button>
                  </div>
                ) : (
                  <p role="status" className="flex items-center gap-2">
                    <Spinner aria-hidden />
                    {m.video_preparing()}
                  </p>
                )}
              </div>
            )}
          </div>
          <div className="mx-auto flex w-full max-w-5xl shrink-0 flex-col gap-3 p-3 pb-[max(--spacing(4),env(safe-area-inset-bottom))]">
            <TrimStrip
              src={begun}
              durationMs={durationMs}
              part={part}
              placeMs={place.placeMs}
              onChange={change}
              onSettle={settle}
              onPlace={(target) => {
                video.current?.pause()
                place.goTo(target)
              }}
            />
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <div className="flex items-center gap-0.5">
                <ActionButton
                  label={playing ? m.trim_pause() : m.trim_play()}
                  shortcut="Space"
                  icon={playing ? PauseIcon : PlayIcon}
                  inactive={!ready}
                  onClick={toggle}
                />
                <ActionButton
                  label={m.trim_start_here()}
                  shortcut={TRIM_KEYS.start}
                  icon={ArrowLeftToLineIcon}
                  inactive={!ready}
                  onClick={startHere}
                />
                <ActionButton
                  label={m.trim_end_here()}
                  shortcut={TRIM_KEYS.end}
                  icon={ArrowRightToLineIcon}
                  inactive={!ready}
                  onClick={endHere}
                />
              </div>
              <p className="ml-auto text-sm tabular-nums">
                {formatTenths(part.startMs)} – {formatTenths(part.endMs)}
                <span className="text-muted-foreground">
                  {' · '}
                  {m.trim_length({ length: formatTenths(part.endMs - part.startMs), whole: formatTenths(durationMs) })}
                </span>
              </p>
            </div>
            {delay !== undefined && (
              <p className="text-xs text-muted-foreground">{m.trim_delay({ seconds: formatSeconds(delay) })}</p>
            )}
          </div>
        </div>
      </div>
    </div>
  )
}
