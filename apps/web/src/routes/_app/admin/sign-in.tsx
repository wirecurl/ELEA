import { createFileRoute } from '@tanstack/react-router'

import { OidcProvidersSection } from '@/components/admin/oidc-providers-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/sign-in')({
  staticData: { title: m.nav_sign_in },
  component: () => (
    <SectionPage>
      <OidcProvidersSection />
    </SectionPage>
  ),
})
