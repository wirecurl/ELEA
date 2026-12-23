import { useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { type FormEvent, useId, useState } from 'react'

import { BackupState } from '@/components/admin/backup-state'
import { RestoreStatus } from '@/components/admin/restore-status'
import { ServerSettings } from '@/components/admin/server-settings'
import { SnapshotsCard } from '@/components/admin/snapshots-card'
import { SectionPage } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Spinner } from '@/components/ui/spinner'
import { Switch } from '@/components/ui/switch'
import { useSaveSettings } from '@/hooks/use-save-settings'
import { meQuery } from '@/lib/api/endpoints'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/backups')({
  staticData: { title: m.nav_backups },
  component: Backups,
})

function Backups() {
  const { username } = useSuspenseQuery(meQuery).data
  return (
    <SectionPage>
      <RestoreStatus username={username} />
      <BackupState />
      <SnapshotsCard username={username} />
      <ServerSettings>{(saved) => <SnapshotsForm saved={saved.snapshotsEnabled} />}</ServerSettings>
    </SectionPage>
  )
}

function SnapshotsForm({ saved }: { saved: boolean }) {
  const id = useId()
  const [enabled, setEnabled] = useState(saved)
  const mutation = useSaveSettings(toastError)
  const changed = enabled !== saved

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (changed) mutation.mutate({ snapshotsEnabled: enabled })
  }

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-4">
      <Card>
        <CardContent>
          <Field orientation="horizontal">
            <FieldContent>
              <FieldLabel htmlFor={id}>{m.settings_snapshots_label()}</FieldLabel>
              <FieldDescription>{m.settings_snapshots_description()}</FieldDescription>
            </FieldContent>
            <Switch id={id} checked={enabled} onCheckedChange={setEnabled} />
          </Field>
        </CardContent>
      </Card>
      <Button type="submit" className="self-start" disabled={!changed || mutation.isPending}>
        {mutation.isPending && <Spinner data-icon="inline-start" />}
        {m.settings_save()}
      </Button>
    </form>
  )
}
