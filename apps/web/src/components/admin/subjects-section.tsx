import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ExternalLinkIcon } from 'lucide-react'
import { type ReactNode, useId } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import {
  downloadSubjectModels,
  serverInfoQuery,
  subjectSelectionQuery,
  updateSubjectSelection,
} from '@/lib/api/endpoints'
import type { SubjectSelection } from '@/lib/api/schema.gen'
import { formatBytes } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ModelError, ModelImport, ModelState } from './model-state'

const BIREFNET = 'https://github.com/ZhengPeng7/BiRefNet'
const EOMT = 'https://github.com/tue-mps/eomt'
const SKYSEG = 'https://github.com/xiongzhu666/Sky-Segmentation-and-Post-processing'
/** Of the model for the subject. The API tells only that of the models for the sky. */
const SUBJECT_SIZE = 224_005_088
const DOWNLOAD_POLL_MS = 1_000
const WAITING_POLL_MS = 5_000

const isReady = ({ model, sky }: SubjectSelection) => model.state === 'ready' && sky.state === 'ready'

/** How much the server downloads when this is turned on. */
const missingSize = ({ model, sky, skySize }: SubjectSelection) =>
  (model.state === 'ready' ? 0 : SUBJECT_SIZE) + (sky.state === 'ready' ? 0 : skySize)

/** How often to look again: quickly while a model downloads, and until all are there. */
function pollInterval(data: SubjectSelection | undefined): number | false {
  if (!data?.enabled || isReady(data)) return false
  // The server tries a failed download again by itself.
  return [data.model, data.sky].some(({ state }) => state === 'downloading') ? DOWNLOAD_POLL_MS : WAITING_POLL_MS
}

/** Whether the server finds the subjects of photos and their sky, where its models come from and whether they are there. */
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
  const download = useMutation({ mutationFn: downloadSubjectModels, onSuccess: saved, onError: toastError })
  const onDownload = status.enabled ? () => download.mutate() : undefined
  /** As where this was turned on before the server could find the sky. */
  const onlySubjects = status.enabled && status.model.state === 'ready'

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardContent className="flex flex-col gap-4">
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel htmlFor={`${id}-enabled`}>{m.subjects_enabled()}</FieldLabel>
              <FieldDescription>
                {m.subjects_enabled_description()}{' '}
                {!status.enabled && !isReady(status) && (
                  <span>{m.subjects_enabled_download({ size: formatBytes(missingSize(status)) })}</span>
                )}
              </FieldDescription>
            </FieldContent>
            <Switch
              id={`${id}-enabled`}
              checked={status.enabled}
              disabled={toggle.isPending}
              onCheckedChange={(enabled) => toggle.mutate(enabled)}
            />
          </Field>
          <Separator />
          <Finding
            title={m.subjects_subject()}
            licence={m.subjects_licence()}
            links={{ [BIREFNET]: m.subjects_licence_link() }}
          >
            <ModelState
              model={status.model}
              size={m.subjects_model_size({ size: formatBytes(SUBJECT_SIZE) })}
              downloading={download.isPending}
              onDownload={onDownload}
            />
          </Finding>
          <Separator />
          <Finding
            title={m.subjects_sky()}
            licence={m.subjects_sky_licence()}
            links={{ [EOMT]: m.subjects_sky_eomt(), [SKYSEG]: m.subjects_sky_skyseg() }}
          >
            <ModelState
              several
              model={status.sky}
              size={(onlySubjects ? m.subjects_sky_missing : m.subjects_sky_size)({
                size: formatBytes(status.skySize),
              })}
              downloading={download.isPending}
              onDownload={onDownload}
            />
          </Finding>
        </CardContent>
      </Card>
      {status.runtimeError != null && <ModelError error={status.runtimeError} />}
      {!isReady(status) && <ModelImport />}
    </div>
  )
}

/** One thing that is found: where its models come from, under which terms, and whether they are there. */
function Finding({
  title,
  licence,
  links,
  children,
}: {
  title: string
  licence: string
  /** What is at each address. */
  links: Record<string, string>
  children: ReactNode
}) {
  const id = useId()
  return (
    <section aria-labelledby={id} className="flex flex-col gap-3">
      <div className="flex flex-col items-start gap-2 text-sm">
        <h3 id={id} className="font-medium">
          {title}
        </h3>
        <p>{licence}</p>
        {Object.entries(links).map(([address, name]) => (
          <a
            key={address}
            href={address}
            target="_blank"
            rel="noreferrer"
            className="inline-flex items-center gap-1 rounded-sm font-medium text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring"
          >
            {name}
            <ExternalLinkIcon aria-hidden className="size-3.5" />
          </a>
        ))}
      </div>
      {children}
    </section>
  )
}
