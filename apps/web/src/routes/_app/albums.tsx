import { createFileRoute } from '@tanstack/react-router'
import { SquareLibraryIcon } from 'lucide-react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/albums')({
  staticData: { title: m.nav_albums },
  component: Albums,
})

function Albums() {
  return (
    <PagePlaceholder
      icon={SquareLibraryIcon}
      title={m.albums_empty_title()}
      description={m.albums_empty_description()}
    />
  )
}
