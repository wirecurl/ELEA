import {
  CircleAlertIcon,
  CircleCheckIcon,
  CirclePauseIcon,
  ClockIcon,
  CopyCheckIcon,
  FilesIcon,
  RotateCcwIcon,
  UploadCloudIcon,
  Trash2Icon,
  XIcon,
} from 'lucide-react'
import { useRef, useState } from 'react'

import { EntryContextMenu } from '@/components/entry-menus'
import { IconButton } from '@/components/icon-button'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverDescription, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { Progress } from '@/components/ui/progress'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Spinner } from '@/components/ui/spinner'
import { isApiError, ORIGINALS_UNAVAILABLE } from '@/lib/api/client'
import { errorMessage } from '@/lib/api/errors'
import type { ActionEntry } from '@/lib/entries'
import { formatBytes, formatCount } from '@/lib/format'
import { savedUploads, uploads, useSavedUploads, useUploads } from '@/lib/upload'
import { cancelUpload } from '@/lib/upload/api'
import { ACCEPTED_FILES } from '@/lib/upload/dropped'
import { isActive, isFinished, summarize, type UploadItem, type UploadSummary } from '@/lib/upload/queue'
import type { SavedUpload } from '@/lib/upload/saved'
import { m } from '@/paraglide/messages'

function summaryText(summary: UploadSummary): string {
  return [
    m.upload_summary({ finished: formatCount(summary.finished), total: formatCount(summary.total) }),
    summary.present > 0 && m.upload_summary_present({ count: formatCount(summary.present) }),
    summary.failed > 0 && m.upload_summary_failed({ count: formatCount(summary.failed) }),
  ]
    .filter(Boolean)
    .join(' · ')
}

/**
 * The uploads of this page's life and those an earlier one left unfinished, behind a button that shows how far they
 * are; nothing while there are none.
 */
export function UploadPanel() {
  const items = useUploads()
  const interrupted = useSavedUploads().filter((saved) => !items.some((item) => item.key === saved.key))
  const [open, setOpen] = useState(false)
  const popup = useRef<HTMLDivElement>(null)
  // New files and newly found unfinished uploads open the panel, so the user sees them.
  const [counts, setCounts] = useState({ items: items.length, interrupted: interrupted.length })
  if (items.length !== counts.items || interrupted.length !== counts.interrupted) {
    setCounts({ items: items.length, interrupted: interrupted.length })
    if (items.length > counts.items || interrupted.length > counts.interrupted) setOpen(true)
  }

  if (items.length === 0 && interrupted.length === 0) return null
  const summary = summarize(items)
  const text = items.length > 0 ? summaryText(summary) : m.upload_interrupted_title()
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <Button variant="ghost" className="rounded-full tabular-nums" aria-label={`${m.upload_title()}: ${text}`} />
        }
      >
        {items.length > 0 ? (
          <>
            <TriggerIcon summary={summary} />
            <span aria-hidden className="max-lg:hidden">
              {formatCount(summary.finished)}/{formatCount(summary.total)}
            </span>
          </>
        ) : (
          <CirclePauseIcon aria-hidden />
        )}
      </PopoverTrigger>
      <PopoverContent
        ref={popup}
        // On the panel itself: a focused button could be pressed by a key meant for something else.
        initialFocus={popup}
        align="end"
        className="w-[min(26rem,calc(100vw-2rem))] gap-0 p-0"
      >
        <div className="flex flex-col gap-2 p-4 pb-3">
          <div className="flex items-center justify-between gap-2">
            <PopoverTitle>{m.upload_title()}</PopoverTitle>
            <div className="flex gap-1">
              {items.some(isFinished) && (
                <Button variant="ghost" size="xs" onClick={() => uploads.clearFinished()}>
                  {m.upload_clear()}
                </Button>
              )}
              {items.some((item) => isActive(item) || item.status === 'failed') && (
                <Button variant="ghost" size="xs" onClick={() => uploads.cancelAll()}>
                  {m.upload_cancel_all()}
                </Button>
              )}
            </div>
          </div>
          {items.length > 0 && (
            <>
              <PopoverDescription>{text}</PopoverDescription>
              <Progress value={Math.round(summary.progress * 100)} aria-label={m.upload_title()} />
            </>
          )}
        </div>
        {interrupted.length > 0 && <Interrupted saved={interrupted} />}
        {items.length > 0 && (
          <ScrollArea className="border-t [&>[data-slot=scroll-area-viewport]]:max-h-80">
            <ul className="flex flex-col py-1">
              {items.map((item) => (
                <Row key={item.id} item={item} />
              ))}
            </ul>
          </ScrollArea>
        )}
      </PopoverContent>
    </Popover>
  )
}

/** Uploads an earlier page left unfinished; picking the same files again continues them. */
function Interrupted({ saved }: { saved: readonly SavedUpload[] }) {
  const input = useRef<HTMLInputElement>(null)
  const discard = () => {
    for (const { key, location } of saved) {
      savedUploads.forget(key)
      // The server removes an abandoned upload a day after its last request anyway.
      cancelUpload(location).catch(() => undefined)
    }
  }
  const actions: ActionEntry[] = [
    { key: 'choose', label: m.upload_choose_files(), icon: FilesIcon, run: () => input.current?.click() },
    { key: 'discard', label: m.upload_interrupted_discard(), icon: Trash2Icon, run: discard },
  ]
  return (
    <EntryContextMenu
      groups={[actions]}
      render={<section aria-label={m.upload_interrupted_title()} className="flex flex-col gap-3 border-t px-4 py-3" />}
    >
      <div className="flex flex-col gap-1">
        <h3 className="text-sm font-medium">{m.upload_interrupted_title()}</h3>
        <p className="text-xs text-muted-foreground">{m.upload_interrupted_description()}</p>
      </div>
      <ScrollArea className="[&>[data-slot=scroll-area-viewport]]:max-h-40">
        <ul className="flex flex-col gap-2">
          {saved.map((upload) => (
            <li key={upload.key} className="flex items-start gap-3 [&>svg]:mt-0.5 [&>svg]:size-4 [&>svg]:shrink-0">
              <CirclePauseIcon aria-hidden className="text-muted-foreground" />
              <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                <p className="truncate text-sm font-medium">{upload.name}</p>
                <p className="text-xs text-muted-foreground">
                  {m.upload_uploading({ sent: formatBytes(upload.offset), size: formatBytes(upload.size) })}
                </p>
              </div>
            </li>
          ))}
        </ul>
      </ScrollArea>
      <div className="flex flex-wrap gap-2">
        <Button size="sm" onClick={() => input.current?.click()}>
          <FilesIcon aria-hidden />
          {m.upload_choose_files()}
        </Button>
        <Button size="sm" variant="ghost" onClick={discard}>
          {m.upload_interrupted_discard()}
        </Button>
      </div>
      <input
        ref={input}
        type="file"
        multiple
        accept={ACCEPTED_FILES}
        hidden
        onChange={(event) => {
          uploads.add(event.currentTarget.files ?? [])
          event.currentTarget.value = ''
        }}
      />
    </EntryContextMenu>
  )
}

function TriggerIcon({ summary }: { summary: UploadSummary }) {
  if (summary.active > 0) return <UploadCloudIcon aria-hidden className="animate-pulse motion-reduce:animate-none" />
  if (summary.failed > 0) return <CircleAlertIcon aria-hidden className="text-destructive" />
  return <CircleCheckIcon aria-hidden className="text-primary" />
}

function StatusIcon({ status }: { status: UploadItem['status'] }) {
  switch (status) {
    case 'waiting':
      return <ClockIcon aria-hidden className="text-muted-foreground" />
    case 'held':
      return <CirclePauseIcon aria-hidden className="text-muted-foreground" />
    case 'checking':
    case 'uploading':
    case 'resuming':
      return <Spinner aria-hidden className="text-muted-foreground" />
    case 'added':
      return <CircleCheckIcon aria-hidden className="text-primary" />
    case 'present':
      return <CopyCheckIcon aria-hidden className="text-muted-foreground" />
    case 'failed':
      return <CircleAlertIcon aria-hidden className="text-destructive" />
  }
}

function statusText(item: UploadItem): string {
  switch (item.status) {
    case 'waiting':
      return m.upload_waiting()
    case 'held':
      return isApiError(item.error, ORIGINALS_UNAVAILABLE) ? m.upload_held_originals() : m.upload_held()
    case 'checking':
      return m.upload_checking()
    case 'uploading':
      return m.upload_uploading({ sent: formatBytes(item.sent), size: formatBytes(item.size) })
    case 'resuming':
      return m.upload_resuming()
    case 'added':
      return m.upload_added()
    case 'present':
      return m.upload_present()
    case 'failed':
      return errorMessage(item.error)
  }
}

function Row({ item }: { item: UploadItem }) {
  const running = item.status === 'uploading' || item.status === 'resuming'
  const actions: ActionEntry[] = []
  if (item.status === 'failed' || item.status === 'held')
    actions.push({
      key: 'retry',
      label: m.upload_retry(),
      icon: RotateCcwIcon,
      run: () => uploads.retry(item.id),
    })
  if (isActive(item) || item.status === 'failed')
    actions.push({
      key: 'cancel',
      label: item.status === 'failed' ? m.upload_remove() : m.upload_cancel(),
      icon: XIcon,
      run: () => uploads.cancel(item.id),
    })
  return (
    <EntryContextMenu
      groups={[actions]}
      render={<li className="flex items-start gap-3 px-4 py-2 [&>svg]:mt-0.5 [&>svg]:size-4 [&>svg]:shrink-0" />}
    >
      <StatusIcon status={item.status} />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <p className="truncate text-sm font-medium">{item.name}</p>
        <p className={item.status === 'failed' ? 'text-xs text-destructive' : 'text-xs text-muted-foreground'}>
          {statusText(item)}
        </p>
        {running && (
          <Progress value={item.size > 0 ? Math.round((item.sent / item.size) * 100) : 0} aria-label={item.name} />
        )}
      </div>
      {actions.map(({ key, label, icon: Icon, run }) => (
        <IconButton key={key} size="icon-xs" label={label} onClick={run}>
          <Icon />
        </IconButton>
      ))}
    </EntryContextMenu>
  )
}
