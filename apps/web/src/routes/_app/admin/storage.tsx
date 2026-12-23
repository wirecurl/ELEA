import { createFileRoute } from '@tanstack/react-router'

import { StorageSection } from '@/components/admin/storage-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/storage')({
  staticData: { title: m.nav_storage },
  component: () => (
    <SectionPage>
      <StorageSection />
    </SectionPage>
  ),
})
