import { createFileRoute } from '@tanstack/react-router'
import { HeartIcon } from 'lucide-react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/favourites')({
  staticData: { title: m.nav_favourites },
  component: Favourites,
})

function Favourites() {
  return (
    <PagePlaceholder
      icon={HeartIcon}
      title={m.favourites_empty_title()}
      description={m.favourites_empty_description()}
    />
  )
}
