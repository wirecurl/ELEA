import { createFileRoute } from '@tanstack/react-router'

import { ImmichSourcesSection } from '@/components/admin/immich-sources-section'
import { ImportFolderSection } from '@/components/admin/import-folder-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/immich')({
  staticData: { title: m.nav_immich },
  component: () => (
    <SectionPage>
      <ImmichSourcesSection />
      <ImportFolderSection />
    </SectionPage>
  ),
})
