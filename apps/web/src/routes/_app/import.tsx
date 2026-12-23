import { createFileRoute } from '@tanstack/react-router'

import { ImportPage } from '@/components/import/import-page'
import { m } from '@/paraglide/messages'

export const Route = createFileRoute('/_app/import')({
  staticData: { title: m.nav_import },
  component: ImportPage,
})
