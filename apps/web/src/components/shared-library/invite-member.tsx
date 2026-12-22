import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { type FormEvent, useId, useState } from 'react'
import { toast } from 'sonner'

import { LoadError } from '@/components/load-error'
import { Button } from '@/components/ui/button'
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '@/components/ui/combobox'
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { inviteToSharedLibrary, libraryInvitationsQuery, userNamesQuery } from '@/lib/api/endpoints'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

interface UserOption {
  value: string
  label: string
}

/** Invites one of the users who is neither a member nor invited yet. */
export function InviteMember({ excluded }: { excluded: ReadonlySet<string> }) {
  const id = useId()
  const queryClient = useQueryClient()
  const users = useQuery(userNamesQuery)
  const [chosen, setChosen] = useState<UserOption | null>(null)
  const [error, setError] = useState<string>()
  const options: UserOption[] = (users.data ?? [])
    .filter((user) => !excluded.has(user.id))
    .map((user) => ({ value: user.id, label: user.name }))

  const invite = useMutation({
    mutationFn: (user: UserOption) => inviteToSharedLibrary(user.value),
    onSuccess: (_, user) => {
      toast.success(m.shared_invite_sent({ name: user.label }))
      setChosen(null)
    },
    onError: toastError,
    onSettled: () => queryClient.invalidateQueries({ queryKey: libraryInvitationsQuery.queryKey }),
  })

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (chosen) invite.mutate(chosen)
    else setError(m.shared_invite_missing())
  }

  if (users.isError) return <LoadError error={users.error} onRetry={() => void users.refetch()} />
  if (users.isPending) return <Skeleton className="h-16" />
  if (options.length === 0) return <p className="text-sm text-muted-foreground">{m.shared_invite_nobody()}</p>
  return (
    <form noValidate onSubmit={submit}>
      <Field data-invalid={error !== undefined}>
        <FieldLabel htmlFor={`${id}-user`}>{m.shared_invite_label()}</FieldLabel>
        <div className="flex max-w-md gap-2">
          <Combobox
            items={options}
            value={chosen}
            onValueChange={(value: UserOption | null) => {
              setChosen(value)
              setError(undefined)
            }}
          >
            <ComboboxInput
              id={`${id}-user`}
              className="min-w-0 flex-1"
              placeholder={m.shared_invite_search()}
              aria-invalid={error !== undefined}
              aria-describedby={`${id}-hint`}
            />
            <ComboboxContent>
              <ComboboxEmpty>{m.shared_invite_search_empty()}</ComboboxEmpty>
              <ComboboxList>
                {(option: UserOption) => (
                  <ComboboxItem key={option.value} value={option}>
                    {option.label}
                  </ComboboxItem>
                )}
              </ComboboxList>
            </ComboboxContent>
          </Combobox>
          <Button type="submit" variant="outline" disabled={invite.isPending}>
            {invite.isPending && <Spinner data-icon="inline-start" />}
            {m.shared_invite()}
          </Button>
        </div>
        {error !== undefined ? (
          <FieldError id={`${id}-hint`}>{error}</FieldError>
        ) : (
          <FieldDescription id={`${id}-hint`}>{m.shared_invite_hint()}</FieldDescription>
        )}
      </Field>
    </form>
  )
}
