import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useId } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldContent, FieldDescription, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { guestAccessQuery, updateGuestAccess } from '@/lib/api/endpoints'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** Whether links to albums may take photos from people without an account. */
export function GuestsSection() {
  const id = useId()
  const queryClient = useQueryClient()
  const access = useQuery(guestAccessQuery)
  const toggle = useMutation({
    mutationFn: updateGuestAccess,
    onSuccess: async (data) => {
      queryClient.setQueryData(guestAccessQuery.queryKey, data)
      toast.success(m.settings_saved())
      await queryClient.invalidateQueries({ queryKey: ['guests'] })
    },
    onError: toastError,
  })
  return (
    <Section title={m.nav_admin_guests()} description={m.guests_admin_description()}>
      {access.isPending ? (
        <Skeleton className="h-28" />
      ) : access.isError ? (
        <LoadError error={access.error} onRetry={() => void access.refetch()} />
      ) : (
        <Card>
          <CardContent>
            <Field orientation="horizontal">
              <FieldContent>
                <FieldLabel htmlFor={id}>{m.guests_enabled()}</FieldLabel>
                <FieldDescription>
                  {access.data.toolsConfined ? m.guests_enabled_description_confined() : m.guests_enabled_description()}
                </FieldDescription>
              </FieldContent>
              <Switch
                id={id}
                checked={access.data.enabled}
                disabled={toggle.isPending}
                onCheckedChange={(enabled) => toggle.mutate(enabled)}
              />
            </Field>
          </CardContent>
        </Card>
      )}
    </Section>
  )
}
