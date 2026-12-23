import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ExternalLinkIcon, Trash2Icon } from 'lucide-react'
import { useId, useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { deleteFaces, downloadFaceModels, facesQuery, updateFaces } from '@/lib/api/endpoints'
import type { FaceRecognition } from '@/lib/api/schema.gen'
import { formatCount, formatDateTime } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ModelError, ModelImport, ModelProgress, ModelState } from './model-state'

const LICENCE = 'https://github.com/deepinsight/insightface#license'
const DOWNLOAD_POLL_MS = 1_000
const SCANNING_POLL_MS = 5_000

/** How often to look again: quickly while the models download, slowly while photos are looked at. */
function pollInterval(data: FaceRecognition | undefined): number | false {
  if (!data?.enabled) return false
  if (data.model.state === 'downloading') return DOWNLOAD_POLL_MS
  // The server tries a failed download again by itself.
  if (data.model.state !== 'ready') return SCANNING_POLL_MS
  return data.scanned < data.total || data.waiting > 0 ? SCANNING_POLL_MS : false
}

/** Whether the server looks for faces, the licence of the models, how far it has come, and forgetting all of it. */
export function FacesSection() {
  const status = useQuery({ ...facesQuery, refetchInterval: (query) => pollInterval(query.state.data) })
  return (
    <Section title={m.nav_faces()} description={m.faces_description()}>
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

function Status({ status }: { status: FaceRecognition }) {
  const id = useId()
  const queryClient = useQueryClient()
  const [asking, setAsking] = useState<'licence' | 'delete'>()
  const saved = (data: FaceRecognition) => {
    queryClient.setQueryData(facesQuery.queryKey, data)
    // The people page says whether faces are looked for.
    void queryClient.invalidateQueries({ queryKey: ['people'] })
  }
  const toggle = useMutation({
    mutationFn: updateFaces,
    onSuccess: (data) => {
      saved(data)
      setAsking(undefined)
      toast.success(m.settings_saved())
    },
    onError: toastError,
  })
  const download = useMutation({ mutationFn: downloadFaceModels, onSuccess: saved, onError: toastError })
  const remove = useMutation({
    mutationFn: deleteFaces,
    onSuccess: async (data) => {
      saved(data)
      setAsking(undefined)
      toast.success(m.faces_deleted())
      await Promise.all(['timeline', 'assets'].map((key) => queryClient.invalidateQueries({ queryKey: [key] })))
    },
    onError: toastError,
  })
  const found = { faces: formatCount(status.faces), people: formatCount(status.people) }

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardContent className="flex flex-col gap-4">
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel htmlFor={`${id}-enabled`}>{m.faces_enabled()}</FieldLabel>
              <FieldDescription>{m.faces_enabled_description()}</FieldDescription>
            </FieldContent>
            <Switch
              id={`${id}-enabled`}
              checked={status.enabled}
              disabled={toggle.isPending}
              onCheckedChange={(enabled) => (enabled ? setAsking('licence') : toggle.mutate({ enabled: false }))}
            />
          </Field>
          <Separator />
          <div className="flex flex-col items-start gap-2 text-sm">
            <p>{m.faces_licence()}</p>
            {status.licenceAcceptedAt != null && (
              <p className="text-muted-foreground">
                {m.faces_licence_accepted({ date: formatDateTime(status.licenceAcceptedAt) })}
              </p>
            )}
            <LicenceLink />
          </div>
          <Separator />
          <ModelState
            model={status.model}
            size={m.faces_model_size()}
            downloading={download.isPending}
            onDownload={status.enabled ? () => download.mutate() : undefined}
          />
          {(status.model.state === 'ready' || status.scanned > 0) && (
            <ModelProgress
              shown={m.faces_scanned({ scanned: formatCount(status.scanned), total: formatCount(status.total) })}
              done={status.scanned}
              total={status.total}
            />
          )}
          {status.faces > 0 && <p className="text-sm text-muted-foreground">{m.faces_found(found)}</p>}
        </CardContent>
      </Card>
      {status.runtimeError != null && <ModelError error={status.runtimeError} />}
      {status.model.state !== 'ready' && <ModelImport />}
      {status.scanned > 0 && (
        <Card>
          <CardContent>
            <Item className="p-0">
              <ItemContent>
                <ItemTitle>{m.faces_delete()}</ItemTitle>
                <ItemDescription className="line-clamp-none">{m.faces_delete_description()}</ItemDescription>
              </ItemContent>
              <ItemActions>
                <Button variant="destructive" onClick={() => setAsking('delete')}>
                  <Trash2Icon data-icon="inline-start" />
                  {m.faces_delete_open()}
                </Button>
              </ItemActions>
            </Item>
          </CardContent>
        </Card>
      )}
      <Dialog open={asking === 'licence'} onOpenChange={(open) => open || toggle.isPending || setAsking(undefined)}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle>{m.faces_accept_title()}</DialogTitle>
            <DialogDescription>{m.faces_accept_description()}</DialogDescription>
          </DialogHeader>
          <div className="flex flex-col items-start gap-3 text-sm">
            <p>{m.faces_licence()}</p>
            <p>{m.faces_accept_biometric()}</p>
            <LicenceLink />
          </div>
          <DialogFooter>
            <DialogClose render={<Button variant="outline" disabled={toggle.isPending} />}>{m.ui_cancel()}</DialogClose>
            <Button disabled={toggle.isPending} onClick={() => toggle.mutate({ enabled: true, acceptLicence: true })}>
              {toggle.isPending && <Spinner data-icon="inline-start" />}
              {m.faces_accept()}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <ConfirmDialog
        open={asking === 'delete'}
        onOpenChange={(open) => open || setAsking(undefined)}
        confirmation={{
          title: m.faces_delete_title(),
          description: m.faces_delete_confirm(found),
          confirm: m.faces_delete_submit(),
          destructive: true,
        }}
        pending={remove.isPending}
        onConfirm={() => remove.mutate()}
      />
    </div>
  )
}

const LicenceLink = () => (
  <a
    href={LICENCE}
    target="_blank"
    rel="noreferrer"
    className="inline-flex items-center gap-1 rounded-sm font-medium text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring"
  >
    {m.faces_licence_link()}
    <ExternalLinkIcon aria-hidden className="size-3.5" />
  </a>
)
