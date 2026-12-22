import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useId } from 'react'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { noticeSettingsQuery, noticesQuery, replaceNoticeSettings } from '@/lib/api/endpoints'
import type { NoticeSettings } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

const KINDS: readonly { key: keyof NoticeSettings; label: () => string; description: () => string }[] = [
  { key: 'trashed', label: m.notice_settings_trashed, description: m.notice_settings_trashed_description },
]

/** Which kinds of notice the user gets, one switch each; they hold for every client. */
export function NoticeSettingsSection() {
  const id = useId()
  const queryClient = useQueryClient()
  const settings = useQuery(noticeSettingsQuery)
  const mutation = useMutation({
    mutationFn: replaceNoticeSettings,
    onSuccess: async (saved) => {
      queryClient.setQueryData(noticeSettingsQuery.queryKey, saved)
      await queryClient.invalidateQueries({ queryKey: noticesQuery.queryKey, exact: true })
    },
    onError: toastError,
  })
  const shown = mutation.isPending ? mutation.variables : settings.data

  let content
  if (settings.isError) {
    content = <LoadError error={settings.error} onRetry={() => void settings.refetch()} />
  } else if (!shown) {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-20" />
  } else {
    content = (
      <Card>
        <CardContent>
          <FieldGroup>
            {KINDS.map((kind) => (
              <Field key={kind.key} orientation="horizontal">
                <FieldContent>
                  <FieldLabel htmlFor={`${id}-${kind.key}`}>{kind.label()}</FieldLabel>
                  <FieldDescription>{kind.description()}</FieldDescription>
                </FieldContent>
                <Switch
                  id={`${id}-${kind.key}`}
                  checked={shown[kind.key]}
                  disabled={mutation.isPending}
                  onCheckedChange={(on) => mutation.mutate({ ...shown, [kind.key]: on })}
                />
              </Field>
            ))}
          </FieldGroup>
        </CardContent>
      </Card>
    )
  }

  return (
    <Section title={m.notice_settings_title()} description={m.notice_settings_description()}>
      {content}
    </Section>
  )
}
