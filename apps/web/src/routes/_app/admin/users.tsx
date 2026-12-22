import { useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'

import { InvitationsSection } from '@/components/admin/invitations-section'
import { UsersSection } from '@/components/admin/users-section'
import { SectionPage } from '@/components/section'
import { meQuery } from '@/lib/api/endpoints'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/users')({
  staticData: { title: m.nav_users },
  component: Users,
})

function Users() {
  const { data: me } = useSuspenseQuery(meQuery)
  return (
    <SectionPage>
      <UsersSection meId={me.id} />
      <InvitationsSection />
    </SectionPage>
  )
}
