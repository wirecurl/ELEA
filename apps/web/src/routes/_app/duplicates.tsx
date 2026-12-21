import { createFileRoute } from '@tanstack/react-router'
import { CopyIcon } from 'lucide-react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/duplicates')({
  staticData: { title: m.nav_duplicates },
  component: Duplicates,
})

function Duplicates() {
  return (
    <PagePlaceholder
      icon={CopyIcon}
      title={m.duplicates_empty_title()}
      description={m.duplicates_empty_description()}
    />
  )
}
