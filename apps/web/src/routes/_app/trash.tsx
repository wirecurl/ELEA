import { createFileRoute } from '@tanstack/react-router'
import { Trash2Icon } from 'lucide-react'

import { PagePlaceholder } from '@/components/page-placeholder'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/trash')({
  staticData: { title: m.nav_trash },
  component: Trash,
})

function Trash() {
  return <PagePlaceholder icon={Trash2Icon} title={m.trash_empty_title()} description={m.trash_empty_description()} />
}
