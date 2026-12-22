import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CircleAlertIcon, CircleCheckIcon, DownloadIcon, HardDriveDownloadIcon } from 'lucide-react'
import { useId } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Item, ItemActions, ItemContent, ItemDescription, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Progress } from '@/components/ui/progress'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { downloadSearchModel, smartSearchQuery, updateSmartSearch } from '@/lib/api/endpoints'
import type { SmartSearch } from '@/lib/api/schema.gen'
import { formatBytes, formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

const DOWNLOAD_POLL_MS = 1_000
const INDEXING_POLL_MS = 5_000

/** How often to look again: quickly while the model downloads, slowly while photos are looked at. */
function pollInterval(data: SmartSearch | undefined): number | false {
  if (!data?.enabled) return false
  if (data.model.state === 'downloading') return DOWNLOAD_POLL_MS
  if (data.model.state === 'ready' && data.indexed < data.total) return INDEXING_POLL_MS
  return false
}

/** Whether smart search is on, the state of its model and how far indexing has come. */
export function SmartSearchSection() {
  const status = useQuery({ ...smartSearchQuery, refetchInterval: (query) => pollInterval(query.state.data) })
  return (
    <Section title={m.nav_smart_search()} description={m.smart_search_description()}>
      {status.isPending ? (
        <Skeleton className="h-40" />
      ) : status.isError ? (
        <LoadError error={status.error} onRetry={() => void status.refetch()} />
      ) : (
        <Status status={status.data} />
      )}
    </Section>
  )
}

function Status({ status }: { status: SmartSearch }) {
  const id = useId()
  const queryClient = useQueryClient()
  const saved = (data: SmartSearch) => queryClient.setQueryData(smartSearchQuery.queryKey, data)
  const toggle = useMutation({
    mutationFn: (enabled: boolean) => updateSmartSearch({ enabled }),
    onSuccess: (data) => {
      saved(data)
      toast.success(m.settings_saved())
    },
    onError: toastError,
  })
  const download = useMutation({ mutationFn: downloadSearchModel, onSuccess: saved, onError: toastError })

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardContent className="flex flex-col gap-4">
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel htmlFor={`${id}-enabled`}>{m.smart_search_enabled()}</FieldLabel>
              <FieldDescription>{m.smart_search_enabled_description()}</FieldDescription>
            </FieldContent>
            <Switch
              id={`${id}-enabled`}
              checked={status.enabled}
              disabled={toggle.isPending}
              onCheckedChange={(enabled) => toggle.mutate(enabled)}
            />
          </Field>
          <Separator />
          <Model status={status} downloading={download.isPending} onDownload={() => download.mutate()} />
          {status.model.state === 'ready' && <Indexing indexed={status.indexed} total={status.total} />}
        </CardContent>
      </Card>
      {status.runtimeError && (
        <Alert variant="destructive">
          <CircleAlertIcon />
          <AlertTitle>{m.smart_search_runtime_error()}</AlertTitle>
          <AlertDescription className="font-mono text-xs break-all whitespace-pre-wrap">
            {status.runtimeError}
          </AlertDescription>
        </Alert>
      )}
      {status.model.state !== 'ready' && (
        <p className="text-sm text-muted-foreground">
          {m.smart_search_import()}
          <br />
          <code className="font-mono text-xs">elea-server import-models &lt;dir&gt;</code>
        </p>
      )}
    </div>
  )
}

function Model({
  status,
  downloading,
  onDownload,
}: {
  status: SmartSearch
  downloading: boolean
  onDownload: () => void
}) {
  const { model } = status
  if (model.state === 'downloading') {
    const shown = m.smart_search_model_downloading({ done: formatBytes(model.done), total: formatBytes(model.total) })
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
          <ItemTitle>{m.smart_search_model_ready()}</ItemTitle>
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
        <ItemTitle>{failed ? m.smart_search_model_failed() : m.smart_search_model_missing()}</ItemTitle>
        <ItemDescription className="line-clamp-none">
          {failed ? model.reason : m.smart_search_model_size()}
        </ItemDescription>
      </ItemContent>
      {status.enabled && (
        <ItemActions>
          <Button variant="outline" disabled={downloading} onClick={onDownload}>
            {downloading ? <Spinner data-icon="inline-start" /> : <DownloadIcon data-icon="inline-start" />}
            {m.smart_search_download()}
          </Button>
        </ItemActions>
      )}
    </Item>
  )
}

function Indexing({ indexed, total }: { indexed: number; total: number }) {
  const shown = m.smart_search_indexed({ indexed: formatCount(indexed), total: formatCount(total) })
  return (
    <div className="flex flex-col gap-2">
      <p className="text-sm text-muted-foreground">{shown}</p>
      {indexed < total && <Progress value={(indexed / total) * 100} aria-label={shown} />}
    </div>
  )
}
