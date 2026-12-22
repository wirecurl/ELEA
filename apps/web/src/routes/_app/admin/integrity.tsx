import { createFileRoute } from '@tanstack/react-router'

import { IntegritySection } from '@/components/admin/integrity-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/integrity')({
  staticData: { title: m.nav_integrity },
  component: () => (
    <SectionPage>
      <IntegritySection />
    </SectionPage>
  ),
})
