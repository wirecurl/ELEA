import { createFileRoute } from '@tanstack/react-router'

import { JobsSection } from '@/components/admin/jobs-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/jobs')({
  staticData: { title: m.nav_jobs },
  component: () => (
    <SectionPage>
      <JobsSection />
    </SectionPage>
  ),
})
