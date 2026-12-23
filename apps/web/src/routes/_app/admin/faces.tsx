import { createFileRoute } from '@tanstack/react-router'

import { FacesSection } from '@/components/admin/faces-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/faces')({
  staticData: { title: m.nav_faces },
  component: () => (
    <SectionPage>
      <FacesSection />
    </SectionPage>
  ),
})
