import { useSuspenseQuery } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'

import { DevicesSection } from '@/components/account/devices-section'
import { PasskeySection } from '@/components/account/passkey-section'
import { PasswordSection } from '@/components/account/password-section'
import { SectionPage } from '@/components/section'
import { SharedLibrarySection } from '@/components/shared-library/shared-library-section'
import { meQuery } from '@/lib/api/endpoints'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/account')({
  staticData: { title: m.nav_account },
  component: Account,
})

function Account() {
  const { data: me } = useSuspenseQuery(meQuery)
  return (
    <SectionPage>
      <SharedLibrarySection />
      <PasswordSection username={me.username} />
      <PasskeySection username={me.username} />
      <DevicesSection />
    </SectionPage>
  )
}
