import { createFileRoute } from '@tanstack/react-router'

import { SubjectsSection } from '@/components/admin/subjects-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/subjects')({
  staticData: { title: m.nav_subjects },
  component: () => (
    <SectionPage>
      <SubjectsSection />
    </SectionPage>
  ),
})
