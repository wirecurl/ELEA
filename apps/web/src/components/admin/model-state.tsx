import { CircleAlertIcon, CircleCheckIcon, DownloadIcon, HardDriveDownloadIcon } from 'lucide-react'

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Progress } from '@/components/ui/progress'
import { Spinner } from '@/components/ui/spinner'
import type { ModelState as State } from '@/lib/api/schema.gen'
import { formatBytes } from '@/lib/format'
import { m } from '@/paraglide/messages'

/** Whether a model is on the server, with its download. */
export function ModelState({
  model,
  size,
  downloading,
  onDownload,
}: {
  model: State
  /** What is said about the size of the download. */
  size: string
  downloading: boolean
  /** Without it there is no button, as while the feature is off. */
  onDownload: (() => void) | undefined
}) {
  if (model.state === 'downloading') {
    const shown = m.model_downloading({ done: formatBytes(model.done), total: formatBytes(model.total) })
    return (
      <Item className="p-0">
        <ItemMedia variant="icon">
          <HardDriveDownloadIcon />
        </ItemMedia>
        <ItemContent>
          <ItemTitle>{shown}</ItemTitle>
          <Progress value={model.total > 0 ? (model.done / model.total) * 100 : null} aria-label={shown} />
        </ItemContent>
      </Item>
    )
  }
  if (model.state === 'ready') {
    return (
      <Item className="p-0">
        <ItemMedia variant="icon" className="text-primary">
          <CircleCheckIcon />
        </ItemMedia>
        <ItemContent>
          <ItemTitle>{m.model_ready()}</ItemTitle>
        </ItemContent>
      </Item>
    )
  }
  const failed = model.state === 'failed'
  return (
    <Item className="p-0">
      <ItemMedia variant="icon" className={failed ? 'text-destructive' : undefined}>
        {failed ? <CircleAlertIcon /> : <DownloadIcon />}
      </ItemMedia>
      <ItemContent>
        <ItemTitle>{failed ? m.model_failed() : m.model_missing()}</ItemTitle>
        <ItemDescription className="line-clamp-none">{failed ? model.reason : size}</ItemDescription>
      </ItemContent>
      {onDownload && (
        <ItemActions>
          <Button variant="outline" disabled={downloading} onClick={onDownload}>
            {downloading ? <Spinner data-icon="inline-start" /> : <DownloadIcon data-icon="inline-start" />}
            {m.model_download()}
          </Button>
        </ItemActions>
      )}
    </Item>
  )
}

/** How far the server has come with looking at the library. */
export function ModelProgress({ shown, done, total }: { shown: string; done: number; total: number }) {
  return (
    <div className="flex flex-col gap-2">
      <p className="text-sm text-muted-foreground">{shown}</p>
      {done < total && <Progress value={(done / total) * 100} aria-label={shown} />}
    </div>
  )
}

/** Why the process that runs the models stopped. */
export function ModelError({ error }: { error: string }) {
  return (
    <Alert variant="destructive">
      <CircleAlertIcon />
      <AlertTitle>{m.model_runtime_error()}</AlertTitle>
      <AlertDescription className="font-mono text-xs break-all whitespace-pre-wrap">{error}</AlertDescription>
    </Alert>
  )
}

/** How a model gets onto a server that cannot download it. */
export function ModelImport() {
  return (
    <p className="text-sm text-muted-foreground">
      {m.model_import()}
      <br />
      <code className="font-mono text-xs">elea-server import-models &lt;dir&gt;</code>
    </p>
  )
}
