import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { type FormEvent, useId, useState } from 'react'
import { toast } from 'sonner'

import { IntegritySection } from '@/components/admin/integrity-section'
import { OidcProvidersSection } from '@/components/admin/oidc-providers-section'
import { SnapshotsCard } from '@/components/admin/snapshots-card'
import { LoadError } from '@/components/load-error'
import { NumberField } from '@/components/number-field'
import { Section, SectionPage } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { isApiError } from '@/lib/api/client'
import { settingsQuery, updateSettings } from '@/lib/api/endpoints'
import { errorMessage } from '@/lib/api/errors'
import type { Settings, SettingsUpdate } from '@/lib/api/schema.gen'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/settings')({
  staticData: { title: m.nav_settings },
  component: SettingsPage,
})

/** The server's limits for the days in the trash. */
const TRASH_DAYS_MIN = 1
const TRASH_DAYS_MAX = 365

function SettingsPage() {
  const settings = useQuery(settingsQuery)

  if (settings.isPending) {
    return (
      <SectionPage>
        <Skeleton className="h-40" />
      </SectionPage>
    )
  }
  if (settings.isError) {
    return (
      <SectionPage>
        <LoadError error={settings.error} onRetry={() => void settings.refetch()} />
      </SectionPage>
    )
  }
  return <SettingsForm saved={settings.data} />
}

function SettingsForm({ saved }: { saved: Settings }) {
  const queryClient = useQueryClient()
  const snapshotsId = useId()
  const [snapshotsEnabled, setSnapshotsEnabled] = useState(saved.snapshotsEnabled)
  const [trashDays, setTrashDays] = useState<number | null>(saved.trashDays)
  const [trashDaysError, setTrashDaysError] = useState<string>()

  const mutation = useMutation({
    mutationFn: updateSettings,
    onSuccess: (settings) => {
      queryClient.setQueryData(settingsQuery.queryKey, settings)
      toast.success(m.settings_saved())
    },
    onError: (error) => {
      if (isApiError(error, 'invalid_trash_days')) setTrashDaysError(errorMessage(error))
      else toastError(error)
    },
  })

  const changes: SettingsUpdate = {
    snapshotsEnabled: snapshotsEnabled === saved.snapshotsEnabled ? undefined : snapshotsEnabled,
    trashDays: trashDays === saved.trashDays ? undefined : trashDays,
  }
  const changed = Object.values(changes).some((value) => value !== undefined)

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const valid =
      trashDays !== null && Number.isInteger(trashDays) && trashDays >= TRASH_DAYS_MIN && trashDays <= TRASH_DAYS_MAX
    setTrashDaysError(valid ? undefined : m.settings_trash_days_invalid())
    if (valid && changed) mutation.mutate(changes)
  }

  return (
    <SectionPage>
      <form noValidate onSubmit={submit} className="flex flex-col gap-12">
        <Section title={m.settings_backups_title()}>
          <Card>
            <CardContent>
              <Field orientation="horizontal">
                <FieldContent>
                  <FieldLabel htmlFor={snapshotsId}>{m.settings_snapshots_label()}</FieldLabel>
                  <FieldDescription>{m.settings_snapshots_description()}</FieldDescription>
                </FieldContent>
                <Switch id={snapshotsId} checked={snapshotsEnabled} onCheckedChange={setSnapshotsEnabled} />
              </Field>
            </CardContent>
          </Card>
          <SnapshotsCard />
        </Section>
        <Section title={m.settings_trash_title()}>
          <Card>
            <CardContent>
              <NumberField
                label={m.settings_trash_days_label()}
                description={m.settings_trash_days_description()}
                error={trashDaysError}
                className="w-28"
                value={trashDays}
                onValueChange={setTrashDays}
                min={TRASH_DAYS_MIN}
                max={TRASH_DAYS_MAX}
                step={1}
                allowOutOfRange
              />
            </CardContent>
          </Card>
        </Section>
        <Button type="submit" className="self-start" disabled={!changed || mutation.isPending}>
          {mutation.isPending && <Spinner data-icon="inline-start" />}
          {m.settings_save()}
        </Button>
      </form>
      <OidcProvidersSection />
      <IntegritySection />
    </SectionPage>
  )
}
