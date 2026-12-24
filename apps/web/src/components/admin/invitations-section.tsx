import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { MailIcon, UserPlusIcon } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { InviteDialog } from '@/components/admin/invite-dialog'
import { ConfirmDialog } from '@/components/confirm-dialog'
import { IconButton } from '@/components/icon-button'
import { LoadError } from '@/components/load-error'
import { Section } from '@/components/section'
import { Button } from '@/components/ui/button'
import { Empty, EmptyContent, EmptyHeader, EmptyTitle } from '@/components/ui/empty'
import { Item, ItemActions, ItemContent, ItemDescription, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item'
import { Skeleton } from '@/components/ui/skeleton'
import { isApiError } from '@/lib/api/client'
import { invitationsQuery, withdrawInvitation } from '@/lib/api/endpoints'
import type { Invitation } from '@/lib/api/schema.gen'
import { formatDateTime } from '@/lib/format'
import { toastError } from '@/lib/toast-error'
import { m } from '@/paraglide/messages'

export function InvitationsSection() {
  const queryClient = useQueryClient()
  const invitations = useQuery(invitationsQuery)
  const [inviting, setInviting] = useState(false)
  const [target, setTarget] = useState<Invitation>()
  const [confirming, setConfirming] = useState(false)

  const withdraw = useMutation({
    mutationFn: (invitation: Invitation) => withdrawInvitation(invitation.id),
    onSuccess: () => toast.success(m.invitations_withdrawn()),
    onError: (error) => {
      if (isApiError(error, 'invitation_not_found')) toast.info(m.invitations_gone())
      else toastError(error)
    },
    onSettled: async () => {
      setConfirming(false)
      await queryClient.invalidateQueries({ queryKey: invitationsQuery.queryKey })
    },
  })

  return (
    <Section
      title={m.invitations_title()}
      description={m.invitations_description()}
      action={
        <IconButton label={m.invitations_create()} onClick={() => setInviting(true)}>
          <UserPlusIcon />
        </IconButton>
      }
    >
      {invitations.isPending ? (
        <Skeleton className="h-18" />
      ) : invitations.isError ? (
        <LoadError error={invitations.error} onRetry={() => void invitations.refetch()} />
      ) : invitations.data.length === 0 ? (
        <Empty className="border border-dashed p-6">
          <EmptyHeader>
            <EmptyTitle className="text-sm font-normal text-muted-foreground">{m.invitations_empty()}</EmptyTitle>
          </EmptyHeader>
          <EmptyContent>
            <Button onClick={() => setInviting(true)}>{m.invitations_create()}</Button>
          </EmptyContent>
        </Empty>
      ) : (
        <ItemGroup>
          {invitations.data.map((invitation) => {
            const role = invitation.admin ? m.invitations_admin() : m.invitations_member()
            const expires = formatDateTime(invitation.expiresAt)
            return (
              <Item key={invitation.id} role="listitem" variant="outline">
                <ItemMedia variant="icon">
                  <MailIcon />
                </ItemMedia>
                <ItemContent className="min-w-0">
                  <ItemTitle>{role}</ItemTitle>
                  <ItemDescription className="line-clamp-none">
                    {m.invitations_expires({ date: expires })}
                    <br />
                    {m.invitations_created({ date: formatDateTime(invitation.createdAt) })}
                  </ItemDescription>
                </ItemContent>
                <ItemActions>
                  <Button
                    variant="outline"
                    size="sm"
                    aria-label={m.invitations_withdraw_label({ role, expires })}
                    onClick={() => {
                      setTarget(invitation)
                      setConfirming(true)
                    }}
                  >
                    {m.invitations_withdraw()}
                  </Button>
                </ItemActions>
              </Item>
            )
          })}
        </ItemGroup>
      )}
      <InviteDialog open={inviting} onOpenChange={setInviting} />
      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        pending={withdraw.isPending}
        onConfirm={() => target && withdraw.mutate(target)}
        confirmation={{
          title: m.invitations_withdraw_title(),
          description: m.invitations_withdraw_description(),
          confirm: m.invitations_withdraw(),
          destructive: true,
        }}
      />
    </Section>
  )
}
