import { createFileRoute } from '@tanstack/react-router'
import { ImagesIcon } from 'lucide-react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/')({
  staticData: { title: m.nav_photos },
  component: Photos,
})

function Photos() {
  return <PagePlaceholder icon={ImagesIcon} title={m.photos_empty_title()} description={m.photos_empty_description()} />
}
