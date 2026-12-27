import { useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'

import { DeletedFilesSection } from '@/components/account/deleted-files-section'
import { DevicesSection } from '@/components/account/devices-section'
import { ExportSection } from '@/components/account/export-section'
import { NavigationSection } from '@/components/account/navigation-section'
import { NoticeSettingsSection } from '@/components/account/notice-settings-section'
import { OidcSection } from '@/components/account/oidc-section'
import { PasskeySection } from '@/components/account/passkey-section'
import { PasswordSection } from '@/components/account/password-section'
import { SectionPage } from '@/components/section'
import { PresetsSection } from '@/components/presets/presets-section'
import { SharedLibrarySection } from '@/components/shared-library/shared-library-section'
import { meQuery } from '@/lib/api/endpoints'
import { errorCode } from '@/lib/error-code'
import { lockExports } from '@/lib/hidden-area'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/account')({
  staticData: { title: m.nav_account },
  validateSearch: (search): { oidc?: 'linked' | 'confirmed'; oidcError?: string } => ({
    oidc: search.oidc === 'linked' || search.oidc === 'confirmed' ? search.oidc : undefined,
    oidcError: errorCode(search.oidcError),
  }),
  onLeave: ({ context }) => lockExports(context.queryClient),
  component: Account,
})

function Account() {
  const { data: me } = useSuspenseQuery(meQuery)
  return (
    <SectionPage>
      <SharedLibrarySection />
      <PresetsSection />
      <NavigationSection />
      <NoticeSettingsSection />
      <PasswordSection username={me.username} />
      <PasskeySection username={me.username} />
      <OidcSection username={me.username} />
      <DevicesSection />
      <DeletedFilesSection />
      <ExportSection username={me.username} />
    </SectionPage>
  )
}
