import { createFileRoute } from '@tanstack/react-router'

import { SmartSearchSection } from '@/components/admin/smart-search-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/smart-search')({
  staticData: { title: m.nav_smart_search },
  component: () => (
    <SectionPage>
      <SmartSearchSection />
    </SectionPage>
  ),
})
