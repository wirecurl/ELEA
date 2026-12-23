import { createFileRoute } from '@tanstack/react-router'

import { GuestsSection } from '@/components/admin/guests-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/guests')({
  staticData: { title: m.nav_admin_guests },
  component: () => (
    <SectionPage>
      <GuestsSection />
    </SectionPage>
  ),
})
