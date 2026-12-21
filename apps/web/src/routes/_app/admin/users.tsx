import { createFileRoute } from '@tanstack/react-router'
import { UsersIcon } from 'lucide-react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/users')({
  staticData: { title: m.nav_users },
  component: Users,
})

function Users() {
  return <PagePlaceholder icon={UsersIcon} title={m.users_empty_title()} description={m.users_empty_description()} />
}
