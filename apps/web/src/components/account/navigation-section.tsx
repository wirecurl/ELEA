import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useId } from 'react'

import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Card, CardContent } from '@/components/ui/card'
import { Field, FieldGroup, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Switch } from '@/components/ui/switch'
import { navigationQuery, replaceNavigation } from '@/lib/api/endpoints'
import { useLibraryDestinations } from '@/lib/library-navigation'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** What the sidebar shows, one switch for each page; the photos have none. */
export function NavigationSection() {
  const id = useId()
  const queryClient = useQueryClient()
  const destinations = useLibraryDestinations()
  const settings = useQuery(navigationQuery)
  const mutation = useMutation({
    mutationFn: replaceNavigation,
    onSuccess: (saved) => queryClient.setQueryData(navigationQuery.queryKey, saved),
    onError: toastError,
  })
  const shown = mutation.isPending ? mutation.variables : settings.data

  let content
  if (shown) {
    content = (
      <Card>
        <CardContent>
          <FieldGroup>
            {destinations.map(
              ({ entry, label, icon: Icon }) =>
                entry && (
                  <Field key={entry} orientation="horizontal">
                    <Icon aria-hidden className="size-4.5 shrink-0 text-muted-foreground" />
                    <FieldLabel htmlFor={`${id}-${entry}`}>{label()}</FieldLabel>
                    <Switch
                      id={`${id}-${entry}`}
                      checked={!shown.hidden.includes(entry)}
                      disabled={mutation.isPending}
                      onCheckedChange={(on) =>
                        mutation.mutate({
                          hidden: on ? shown.hidden.filter((hidden) => hidden !== entry) : [...shown.hidden, entry],
                        })
                      }
                    />
                  </Field>
                ),
            )}
          </FieldGroup>
        </CardContent>
      </Card>
    )
  } else if (settings.isError) {
    content = <LoadError error={settings.error} onRetry={() => void settings.refetch()} />
  } else {
    content = <Skeleton role="status" aria-label={m.ui_loading()} className="h-80" />
  }

  return (
    <Section title={m.navigation_settings_title()} description={m.navigation_settings_description()}>
      {content}
    </Section>
  )
}
