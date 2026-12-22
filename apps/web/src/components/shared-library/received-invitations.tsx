import { useMutation, useQueryClient } from '@tanstack/react-query'
import { UsersIcon } from 'lucide-react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Spinner } from '@/components/ui/spinner'
import { acceptLibraryInvitation, declineLibraryInvitation } from '@/lib/api/endpoints'
import type { SharedLibraryInvitation } from '@/lib/api/schema.gen'
import { formatDate } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

/** Invitations into the shared library the user received, to accept or decline. */
export function ReceivedInvitations({ invitations }: { invitations: readonly SharedLibraryInvitation[] }) {
  const queryClient = useQueryClient()
  const answer = useMutation({
    mutationFn: ({ invitation, accept }: { invitation: SharedLibraryInvitation; accept: boolean }) =>
      accept ? acceptLibraryInvitation(invitation.id) : declineLibraryInvitation(invitation.id),
    onSuccess: (_, { accept }) => toast.success(accept ? m.shared_joined() : m.shared_declined()),
    onError: toastError,
    // Joining shows a whole library more, everywhere.
    onSettled: () => queryClient.invalidateQueries(),
  })

  return (
    <ItemGroup>
      {invitations.map((invitation) => {
        const pending = answer.isPending && answer.variables.invitation.id === invitation.id
        return (
          <Item key={invitation.id} role="listitem" variant="outline">
            <ItemMedia variant="icon">
              <UsersIcon />
            </ItemMedia>
            <ItemContent>
              <ItemTitle>{m.shared_invited_you({ name: invitation.invitedBy.name })}</ItemTitle>
              <ItemDescription className="line-clamp-none">
                {m.shared_invited_on({ date: formatDate(invitation.createdAt) })}
              </ItemDescription>
            </ItemContent>
            <ItemActions>
              <Button
                variant="outline"
                size="sm"
                disabled={answer.isPending}
                onClick={() => answer.mutate({ invitation, accept: false })}
              >
                {pending && !answer.variables.accept && <Spinner data-icon="inline-start" />}
                {m.shared_decline()}
              </Button>
              <Button size="sm" disabled={answer.isPending} onClick={() => answer.mutate({ invitation, accept: true })}>
                {pending && answer.variables.accept && <Spinner data-icon="inline-start" />}
                {m.shared_accept()}
              </Button>
            </ItemActions>
          </Item>
        )
      })}
    </ItemGroup>
  )
}
