import { CircleAlertIcon, CircleCheckIcon, DownloadIcon, HardDriveDownloadIcon } from 'lucide-react'

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Progress } from '@/components/ui/progress'
import { Spinner } from '@/components/ui/spinner'
import type { ModelState as State } from '@/lib/api/schema.gen'
import { formatBytes } from '@/lib/format'
import { m } from '@/paraglide/messages'

interface Words {
  missing: () => string
  downloading: (of: { done: string; total: string }) => string
  ready: () => string
  failed: () => string
  download: () => string
}
const ONE: Words = {
  missing: m.model_missing,
  downloading: m.model_downloading,
  ready: m.model_ready,
  failed: m.model_failed,
  download: m.model_download,
}
const SEVERAL: Words = {
  missing: m.models_missing,
  downloading: m.models_downloading,
  ready: m.models_ready,
  failed: m.models_failed,
  download: m.models_download,
}

/** Whether a model is on the server, or `several` that are of use only together, with the download. */
export function ModelState({
  model,
  size,
  downloading,
  onDownload,
  several = false,
}: {
  model: State
  /** What is said about the size of the download. */
  size: string
  downloading: boolean
  /** Only while the feature is on. Without it there is no button, and a failed download is no more than a missing model. */
  onDownload: (() => void) | undefined
  several?: boolean
}) {
  const words = several ? SEVERAL : ONE
  if (model.state === 'downloading') {
    const shown = words.downloading({ done: formatBytes(model.done), total: formatBytes(model.total) })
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
          <ItemTitle>{words.ready()}</ItemTitle>
        </ItemContent>
      </Item>
    )
  }
  const failed = onDownload !== undefined && model.state === 'failed'
  return (
    <Item className="p-0">
      <ItemMedia variant="icon" className={failed ? 'text-destructive' : undefined}>
        {failed ? <CircleAlertIcon /> : <DownloadIcon />}
      </ItemMedia>
      <ItemContent>
        <ItemTitle>{failed ? words.failed() : words.missing()}</ItemTitle>
        {failed && <ItemDescription className="line-clamp-none">{model.reason}</ItemDescription>}
        <ItemDescription className="line-clamp-none">{size}</ItemDescription>
      </ItemContent>
      {onDownload && (
        <ItemActions>
          <Button variant="outline" disabled={downloading} onClick={onDownload}>
            {downloading ? <Spinner data-icon="inline-start" /> : <DownloadIcon data-icon="inline-start" />}
            {words.download()}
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
