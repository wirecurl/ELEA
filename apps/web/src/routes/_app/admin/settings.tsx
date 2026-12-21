import { createFileRoute } from '@tanstack/react-router'
import { SettingsIcon } from 'lucide-react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/settings')({
  staticData: { title: m.nav_settings },
  component: Settings,
})

function Settings() {
  return (
    <PagePlaceholder
      icon={SettingsIcon}
      title={m.settings_empty_title()}
      description={m.settings_empty_description()}
    />
  )
}
