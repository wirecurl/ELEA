import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Trash2Icon } from 'lucide-react'
import { useId, useState } from 'react'
import { toast } from 'sonner'

import { ConfirmDialog } from '@/components/confirm-dialog'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Item, ItemActions, ItemContent, ItemDescription, ItemTitle } from '@/components/ui/item'
import { Separator } from '@/components/ui/separator'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { deleteTexts, downloadTextModels, textRecognitionQuery, updateTextRecognition } from '@/lib/api/endpoints'
import type { TextRecognition } from '@/lib/api/schema.gen'
import { formatCount } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

import { ModelError, ModelImport, ModelProgress, ModelState } from './model-state'

const DOWNLOAD_POLL_MS = 1_000
const READING_POLL_MS = 5_000

/** How often to look again: quickly while the models download, slowly while photos are read. */
function pollInterval(data: TextRecognition | undefined): number | false {
  if (!data?.enabled) return false
  if (data.model.state === 'downloading') return DOWNLOAD_POLL_MS
  // The server tries a failed download again by itself.
  if (data.model.state !== 'ready') return READING_POLL_MS
  return data.read < data.total ? READING_POLL_MS : false
}

/** Whether the server reads the text in photos, how far it has come, and forgetting all of it. */
export function TextRecognitionSection() {
  const status = useQuery({ ...textRecognitionQuery, refetchInterval: (query) => pollInterval(query.state.data) })
  return (
    <Section title={m.nav_text_recognition()} description={m.text_recognition_description()}>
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

function Status({ status }: { status: TextRecognition }) {
  const id = useId()
  const queryClient = useQueryClient()
  const [asking, setAsking] = useState(false)
  const saved = (data: TextRecognition) => {
    queryClient.setQueryData(textRecognitionQuery.queryKey, data)
    // Searches find by the text, and the viewer shows it.
    return Promise.all(
      [['timeline', 'search'], ['assets']].map((queryKey) => queryClient.invalidateQueries({ queryKey })),
    )
  }
  const toggle = useMutation({
    mutationFn: (enabled: boolean) => updateTextRecognition({ enabled }),
    onSuccess: (data) => {
      void saved(data)
      toast.success(m.settings_saved())
    },
    onError: toastError,
  })
  const download = useMutation({
    mutationFn: downloadTextModels,
    onSuccess: (data) => queryClient.setQueryData(textRecognitionQuery.queryKey, data),
    onError: toastError,
  })
  const remove = useMutation({
    mutationFn: deleteTexts,
    onSuccess: (data) => {
      void saved(data)
      setAsking(false)
      toast.success(m.text_recognition_deleted())
    },
    onError: toastError,
  })
  const withText = { count: status.withText, shown: formatCount(status.withText) }

  return (
    <div className="flex flex-col gap-4">
      <Card>
        <CardContent className="flex flex-col gap-4">
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel htmlFor={`${id}-enabled`}>{m.text_recognition_enabled()}</FieldLabel>
              <FieldDescription>{m.text_recognition_enabled_description()}</FieldDescription>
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
            size={m.text_recognition_model_size()}
            downloading={download.isPending}
            onDownload={status.enabled ? () => download.mutate() : undefined}
          />
          {(status.model.state === 'ready' || status.read > 0) && (
            <ModelProgress
              shown={m.text_recognition_read({ read: formatCount(status.read), total: formatCount(status.total) })}
              done={status.read}
              total={status.total}
            />
          )}
          {status.withText > 0 && <p className="text-sm text-muted-foreground">{m.text_recognition_found(withText)}</p>}
        </CardContent>
      </Card>
      {status.runtimeError != null && <ModelError error={status.runtimeError} />}
      {status.model.state !== 'ready' && <ModelImport />}
      {status.read > 0 && (
        <Card>
          <CardContent>
            <Item className="p-0">
              <ItemContent>
                <ItemTitle>{m.text_recognition_delete()}</ItemTitle>
                <ItemDescription className="line-clamp-none">{m.text_recognition_delete_description()}</ItemDescription>
              </ItemContent>
              <ItemActions>
                <Button variant="destructive" onClick={() => setAsking(true)}>
                  <Trash2Icon data-icon="inline-start" />
                  {m.text_recognition_delete_open()}
                </Button>
              </ItemActions>
            </Item>
          </CardContent>
        </Card>
      )}
      <ConfirmDialog
        open={asking}
        onOpenChange={setAsking}
        confirmation={{
          title: m.text_recognition_delete_title(),
          description: m.text_recognition_delete_confirm(),
          confirm: m.text_recognition_delete_submit(),
          destructive: true,
        }}
        pending={remove.isPending}
        onConfirm={() => remove.mutate()}
      />
    </div>
  )
}
