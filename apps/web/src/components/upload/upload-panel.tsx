import {
  CircleAlertIcon,
  CircleCheckIcon,
  ClockIcon,
  CopyCheckIcon,
  RotateCcwIcon,
  UploadCloudIcon,
  XIcon,
} from 'lucide-react'
import { useRef, useState } from 'react'

import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverDescription, PopoverTitle, PopoverTrigger } from '@/components/ui/popover'
import { Progress } from '@/components/ui/progress'
import { ScrollArea } from '@/components/ui/scroll-area'
import { Spinner } from '@/components/ui/spinner'
import { errorMessage } from '@/lib/api/errors'
import { formatBytes, formatCount } from '@/lib/format'
import { uploads, useUploads } from '@/lib/upload'
import { isActive, isFinished, summarize, type UploadItem, type UploadSummary } from '@/lib/upload/queue'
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

/** The uploads of this page's life, behind a button that shows how far they are; nothing while there are none. */
export function UploadPanel() {
  const items = useUploads()
  const [open, setOpen] = useState(false)
  const popup = useRef<HTMLDivElement>(null)
  // New files open the panel, so the user sees them arrive.
  const [count, setCount] = useState(items.length)
  if (items.length !== count) {
    setCount(items.length)
    if (items.length > count) setOpen(true)
  }

  if (items.length === 0) return null
  const summary = summarize(items)
  const text = summaryText(summary)
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <Button variant="ghost" className="rounded-full tabular-nums" aria-label={`${m.upload_title()}: ${text}`} />
        }
      >
        <TriggerIcon summary={summary} />
        <span aria-hidden className="max-sm:hidden">
          {formatCount(summary.finished)}/{formatCount(summary.total)}
        </span>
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
          <PopoverDescription>{text}</PopoverDescription>
          <Progress value={Math.round(summary.progress * 100)} aria-label={m.upload_title()} />
        </div>
        <ScrollArea className="border-t [&>[data-slot=scroll-area-viewport]]:max-h-80">
          <ul className="flex flex-col py-1">
            {items.map((item) => (
              <Row key={item.id} item={item} />
            ))}
          </ul>
        </ScrollArea>
      </PopoverContent>
    </Popover>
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
  return (
    <li className="flex items-start gap-3 px-4 py-2 [&>svg]:mt-0.5 [&>svg]:size-4 [&>svg]:shrink-0">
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
      {item.status === 'failed' && (
        <Button variant="ghost" size="icon-xs" aria-label={m.upload_retry()} onClick={() => uploads.retry(item.id)}>
          <RotateCcwIcon />
        </Button>
      )}
      {(isActive(item) || item.status === 'failed') && (
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={item.status === 'failed' ? m.upload_remove() : m.upload_cancel()}
          onClick={() => uploads.cancel(item.id)}
        >
          <XIcon />
        </Button>
      )}
    </li>
  )
}
