import { createFileRoute } from '@tanstack/react-router'
import { type FormEvent, useState } from 'react'

import { ServerSettings } from '@/components/admin/server-settings'
import { NumberField } from '@/components/number-field'
import { SectionPage } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Card, CardContent } from '@/components/ui/card'
import { Spinner } from '@/components/ui/spinner'
import { useSaveSettings } from '@/hooks/use-save-settings'
import { isApiError } from '@/lib/api/client'
import { errorMessage } from '@/lib/api/errors'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/trash')({
  staticData: { title: m.nav_trash },
  component: () => (
    <SectionPage>
      <ServerSettings>{(saved) => <TrashDaysForm saved={saved.trashDays} />}</ServerSettings>
    </SectionPage>
  ),
})

/** The server's limits for the days in the trash. */
const TRASH_DAYS_MIN = 1
const TRASH_DAYS_MAX = 365

function TrashDaysForm({ saved }: { saved: number }) {
  const [days, setDays] = useState<number | null>(saved)
  const [error, setError] = useState<string>()
  const mutation = useSaveSettings((failure) => {
    if (isApiError(failure, 'invalid_trash_days')) setError(errorMessage(failure))
    else toastError(failure)
  })

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (days === null || !Number.isInteger(days) || days < TRASH_DAYS_MIN || days > TRASH_DAYS_MAX) {
      setError(m.settings_trash_days_invalid())
      return
    }
    setError(undefined)
    if (days !== saved) mutation.mutate({ trashDays: days })
  }

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-4">
      <Card>
        <CardContent>
          <NumberField
            label={m.settings_trash_days_label()}
            description={m.settings_trash_days_description()}
            error={error}
            className="w-28"
            value={days}
            onValueChange={setDays}
            min={TRASH_DAYS_MIN}
            max={TRASH_DAYS_MAX}
            step={1}
            allowOutOfRange
          />
        </CardContent>
      </Card>
      <Button type="submit" className="self-start" disabled={days === saved || mutation.isPending}>
        {mutation.isPending && <Spinner data-icon="inline-start" />}
        {m.settings_save()}
      </Button>
    </form>
  )
}
