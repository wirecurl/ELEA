import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useId } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { downloadSearchModel, smartSearchQuery, updateSmartSearch } from '@/lib/api/endpoints'
import type { SmartSearch } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ModelError, ModelImport, ModelProgress, ModelState } from './model-state'

const DOWNLOAD_POLL_MS = 1_000
const INDEXING_POLL_MS = 5_000

/** How often to look again: quickly while the model downloads, slowly while photos are looked at. */
function pollInterval(data: SmartSearch | undefined): number | false {
  if (!data?.enabled) return false
  if (data.model.state === 'downloading') return DOWNLOAD_POLL_MS
  // The server tries a failed download again by itself.
  if (data.model.state !== 'ready') return INDEXING_POLL_MS
  return data.indexed < data.total ? INDEXING_POLL_MS : false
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
          <ModelState
            model={status.model}
            size={m.smart_search_model_size()}
            downloading={download.isPending}
            onDownload={status.enabled ? () => download.mutate() : undefined}
          />
          {status.model.state === 'ready' && (
            <ModelProgress
              shown={m.smart_search_indexed({ indexed: formatCount(status.indexed), total: formatCount(status.total) })}
              done={status.indexed}
              total={status.total}
            />
          )}
        </CardContent>
      </Card>
      {status.runtimeError && <ModelError error={status.runtimeError} />}
      {status.model.state !== 'ready' && <ModelImport />}
    </div>
  )
}
