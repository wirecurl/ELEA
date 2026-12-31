import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ExternalLinkIcon } from 'lucide-react'
import { useId } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import {
  downloadSubjectModel,
  serverInfoQuery,
  subjectSelectionQuery,
  updateSubjectSelection,
} from '@/lib/api/endpoints'
import type { SubjectSelection } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ModelError, ModelImport, ModelState } from './model-state'

const PROJECT = 'https://github.com/ZhengPeng7/BiRefNet'
const DOWNLOAD_POLL_MS = 1_000
const WAITING_POLL_MS = 5_000

/** How often to look again: quickly while the model downloads, and until it is there. */
function pollInterval(data: SubjectSelection | undefined): number | false {
  if (!data?.enabled || data.model.state === 'ready') return false
  // The server tries a failed download again by itself.
  return data.model.state === 'downloading' ? DOWNLOAD_POLL_MS : WAITING_POLL_MS
}

/** Whether the server finds the subjects of photos, where its model comes from and whether that is there. */
export function SubjectsSection() {
  const status = useQuery({ ...subjectSelectionQuery, refetchInterval: (query) => pollInterval(query.state.data) })
  return (
    <Section title={m.nav_subjects()} description={m.subjects_description()}>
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

function Status({ status }: { status: SubjectSelection }) {
  const id = useId()
  const queryClient = useQueryClient()
  const saved = (data: SubjectSelection) => queryClient.setQueryData(subjectSelectionQuery.queryKey, data)
  const toggle = useMutation({
    mutationFn: (enabled: boolean) => updateSubjectSelection({ enabled }),
    onSuccess: (data) => {
      saved(data)
      // The editor offers the selection by what the server says it can do.
      void queryClient.invalidateQueries({ queryKey: serverInfoQuery.queryKey })
      toast.success(m.settings_saved())
    },
    onError: toastError,
  })
  const download = useMutation({ mutationFn: downloadSubjectModel, onSuccess: saved, onError: toastError })

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardContent className="flex flex-col gap-4">
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel htmlFor={`${id}-enabled`}>{m.subjects_enabled()}</FieldLabel>
              <FieldDescription>{m.subjects_enabled_description()}</FieldDescription>
            </FieldContent>
            <Switch
              id={`${id}-enabled`}
              checked={status.enabled}
              disabled={toggle.isPending}
              onCheckedChange={(enabled) => toggle.mutate(enabled)}
            />
          </Field>
          <Separator />
          <div className="flex flex-col items-start gap-2 text-sm">
            <p>{m.subjects_licence()}</p>
            <a
              href={PROJECT}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1 rounded-sm font-medium text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring"
            >
              {m.subjects_licence_link()}
              <ExternalLinkIcon aria-hidden className="size-3.5" />
            </a>
          </div>
          <Separator />
          <ModelState
            model={status.model}
            size={m.subjects_model_size()}
            downloading={download.isPending}
            onDownload={status.enabled ? () => download.mutate() : undefined}
          />
        </CardContent>
      </Card>
      {status.runtimeError != null && <ModelError error={status.runtimeError} />}
      {status.model.state !== 'ready' && <ModelImport />}
    </div>
  )
}
