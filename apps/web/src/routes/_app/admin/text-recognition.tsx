import { createFileRoute } from '@tanstack/react-router'

import { TextRecognitionSection } from '@/components/admin/text-recognition-section'
import { SectionPage } from '@/components/section'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/admin/text-recognition')({
  staticData: { title: m.nav_text_recognition },
  component: () => (
    <SectionPage>
      <TextRecognitionSection />
    </SectionPage>
  ),
})
