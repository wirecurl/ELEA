import { useQuery } from '@tanstack/react-query'
import { Link, useLocation } from '@tanstack/react-router'
import { MailIcon } from 'lucide-react'

import { ActionAlert } from '@/components/action-alert'
import { AlertDescription, AlertTitle } from '@/components/ui/alert'
import { Button } from '@/components/ui/button'
import { librariesQuery, libraryInvitationsQuery, meQuery } from '@/lib/api/endpoints'
import { m } from '@/paraglide/messages'

/** Tells a user outside the shared library, on every page but the account, that they were invited into it. */
export function InvitationNotice() {
  const me = useQuery(meQuery).data
  const libraries = useQuery(librariesQuery).data
  const member = libraries?.some((library) => library.kind === 'shared')
  const invitations = useQuery({ ...libraryInvitationsQuery, enabled: member === false }).data
  const onAccount = useLocation({ select: (location) => location.pathname === '/account' })
  const invitation = invitations?.find((entry) => entry.user.id === me?.id)
  if (onAccount || member !== false || !invitation) return null
  return (
    <ActionAlert
      role="status"
      className="mb-6"
      action={
        <Button size="sm" variant="outline" nativeButton={false} render={<Link to="/account" />}>
          {m.shared_notice_show()}
        </Button>
      }
    >
      <MailIcon />
      <AlertTitle>{m.shared_notice_title()}</AlertTitle>
      <AlertDescription>{m.shared_invited_you({ name: invitation.invitedBy.name })}</AlertDescription>
    </ActionAlert>
  )
}
